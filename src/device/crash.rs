//! Keeps the reason for a crash over the restart, for a device whose USB port nobody reads.

use std::{
    ffi::{CStr, c_char},
    fmt::{self, Write},
    ptr::{addr_of, addr_of_mut},
    sync::{
        OnceLock,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
};

use esp_idf_svc::sys;

static FAILED: AtomicU32 = AtomicU32::new(0);
static BEFORE: OnceLock<Option<String>> = OnceLock::new();

const MAGIC: u32 = 0x4352_4153;

struct Note {
    magic: u32,
    len: usize,
    text: [u8; 160],
}

/// Memory that a restart does not clear. After power is connected it holds anything.
#[unsafe(link_section = ".rtc_noinit")]
static mut NOTE: Note = Note {
    magic: 0,
    len: 0,
    text: [0; 160],
};

/// Writes without allocating, and drops what does not fit. Two tasks at once could mix their texts, which does no harm.
struct Writer;

impl Write for Writer {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for byte in s.bytes() {
            unsafe {
                let len = addr_of!(NOTE.len).read_volatile();
                if len >= 160 {
                    return Ok(());
                }
                addr_of_mut!(NOTE.text).cast::<u8>().add(len).write_volatile(byte);
                addr_of_mut!(NOTE.len).write_volatile(len + 1);
            }
        }
        Ok(())
    }
}

fn note(text: fmt::Arguments<'_>) {
    unsafe {
        addr_of_mut!(NOTE.len).write_volatile(0);
        addr_of_mut!(NOTE.magic).write_volatile(MAGIC);
    }
    let _ = Writer.write_fmt(text);
}

fn task() -> &'static str {
    let name = unsafe { sys::pcTaskGetName(std::ptr::null_mut()) };
    if name.is_null() {
        return "?";
    }
    unsafe { CStr::from_ptr(name) }.to_str().unwrap_or("?")
}

/// Not every failed allocation ends in a crash, but the last one before a crash is worth knowing.
unsafe extern "C" fn allocation_failed(size: usize, _caps: u32, _function: *const c_char) {
    FAILED.fetch_add(1, Relaxed);
    let free = unsafe { sys::heap_caps_get_free_size(sys::MALLOC_CAP_8BIT) };
    let block = unsafe { sys::heap_caps_get_largest_free_block(sys::MALLOC_CAP_8BIT) };
    note(format_args!(
        "task {} got no {size} bytes of memory, {free} free, largest block {block}",
        task()
    ));
}

/// How many allocations have failed since the start.
pub fn failed_allocations() -> u32 {
    FAILED.load(Relaxed)
}

/// What was noted before the restart.
pub fn before() -> Option<&'static str> {
    BEFORE.get()?.as_deref()
}

/// Keeps what was noted before the restart, and starts to take notes.
pub fn install() {
    let before = unsafe {
        let len = addr_of!(NOTE.len).read_volatile();
        let valid = addr_of!(NOTE.magic).read_volatile() == MAGIC && len <= 160;
        addr_of_mut!(NOTE.magic).write_volatile(0);
        valid.then(|| {
            let text = addr_of!(NOTE.text).read_volatile();
            String::from_utf8_lossy(&text[..len]).into_owned()
        })
    };
    unsafe { sys::heap_caps_register_failed_alloc_callback(Some(allocation_failed)) };
    std::panic::set_hook(Box::new(|info| note(format_args!("task {}: {info}", task()))));
    let _ = BEFORE.set(before);
}
