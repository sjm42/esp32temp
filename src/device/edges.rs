//! Timestamps every edge of GDO0 in a plain ESP-IDF interrupt handler.
//!
//! esp-idf-hal turns a GPIO interrupt off each time it fires, which would lose edges. The RMT peripheral ends a
//! reception only on silence, and GDO0 has none: it carries noise whenever there is no signal.

use std::{
    ffi::c_void,
    sync::atomic::{AtomicU32, Ordering::*},
};

use esp_idf_hal::gpio::{Input, PinDriver};
use esp_idf_sys::{self as sys, esp};
use esp32auriol::decoder::Span;

/// Noise makes some 800 edges per second, so this covers more than 2 s.
const SIZE: usize = 2048;
/// Each entry is the time in us, with the level after the edge in the top bit.
static RING: [AtomicU32; SIZE] = [const { AtomicU32::new(0) }; SIZE];
/// Total entries written and read. Only the interrupt writes HEAD and only `Edges` writes TAIL.
static HEAD: AtomicU32 = AtomicU32::new(0);
static TAIL: AtomicU32 = AtomicU32::new(0);
static LOST: AtomicU32 = AtomicU32::new(0);

const HIGH: u32 = 1 << 31;

#[unsafe(link_section = ".iram1.gdo0_isr")]
unsafe extern "C" fn on_edge(pin: *mut c_void) {
    let now = unsafe { sys::esp_timer_get_time() } as u32 & !HIGH;
    let level = if unsafe { sys::gpio_get_level(pin as sys::gpio_num_t) } != 0 {
        HIGH
    } else {
        0
    };
    let head = HEAD.load(Relaxed);
    if head.wrapping_sub(TAIL.load(Acquire)) >= SIZE as u32 {
        LOST.store(LOST.load(Relaxed).wrapping_add(1), Relaxed);
        return;
    }
    RING[head as usize % SIZE].store(now | level, Relaxed);
    HEAD.store(head.wrapping_add(1), Release);
}

pub struct Edges<'a> {
    pin: PinDriver<'a, Input>,
    last: Option<u32>,
}

impl<'a> Edges<'a> {
    pub fn new(pin: PinDriver<'a, Input>) -> anyhow::Result<Self> {
        let gpio = pin.pin() as sys::gpio_num_t;
        unsafe {
            esp!(sys::gpio_install_isr_service(0))?;
            esp!(sys::gpio_set_intr_type(gpio, sys::gpio_int_type_t_GPIO_INTR_ANYEDGE))?;
            esp!(sys::gpio_isr_handler_add(gpio, Some(on_edge), gpio as *mut c_void))?;
        }
        Ok(Self { pin, last: None })
    }

    /// Turns capture on or off and drops what was captured before.
    pub fn enable(&mut self, on: bool) -> anyhow::Result<()> {
        let gpio = self.pin.pin() as sys::gpio_num_t;
        esp!(unsafe {
            if on {
                sys::gpio_intr_enable(gpio)
            } else {
                sys::gpio_intr_disable(gpio)
            }
        })?;
        TAIL.store(HEAD.load(Acquire), Release);
        self.last = None;
        Ok(())
    }

    /// The next completed span, if any.
    pub fn next(&mut self) -> Option<Span> {
        loop {
            let tail = TAIL.load(Relaxed);
            if tail == HEAD.load(Acquire) {
                return None;
            }
            let edge = RING[tail as usize % SIZE].load(Relaxed);
            TAIL.store(tail.wrapping_add(1), Release);
            if let Some(last) = self.last.replace(edge) {
                return Some(Span {
                    high: last & HIGH != 0,
                    us: (edge & !HIGH).wrapping_sub(last & !HIGH) & !HIGH,
                });
            }
        }
    }

    /// Edges captured and lost since boot.
    pub fn counts() -> (u32, u32) {
        (HEAD.load(Relaxed), LOST.load(Relaxed))
    }
}
