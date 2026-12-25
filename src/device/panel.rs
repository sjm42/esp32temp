//! The BOOT button and the LED.

use std::{
    thread::sleep,
    time::{Duration, Instant},
};

use esp_idf_hal::gpio::{Input, Output, PinDriver};
use log::{info, warn};

use super::{app::App, board::LED_ON_LOW};

const TICK: Duration = Duration::from_millis(50);
const RESET_HOLD: Duration = Duration::from_secs(5);

/// Short press: restart with the setup network. Held for 5 s: erase the settings, with the LED blinking until then.
/// The LED is on in setup and flashes for each accepted reading.
pub fn run(app: &App, button: &PinDriver<Input>, mut led: PinDriver<Output>) -> anyhow::Result<()> {
    let mut pressed: Option<Instant> = None;
    let mut accepted = 0;
    let mut flash = 0;
    let mut ticks = 0_u32;
    loop {
        ticks = ticks.wrapping_add(1);
        match (button.is_low(), pressed) {
            (true, None) => pressed = Some(Instant::now()),
            (true, Some(since)) if since.elapsed() >= RESET_HOLD => {
                warn!("Button: erasing the settings");
                app.factory_reset()?;
                set(&mut led, true)?;
                loop {
                    sleep(TICK);
                }
            }
            (false, Some(since)) => {
                pressed = None;
                if since.elapsed() >= TICK {
                    info!("Button: restarting with the setup network");
                    app.request_setup()?;
                }
            }
            _ => {}
        }
        let now = app.with_registry(|r, _| r.accepted());
        if now != accepted {
            (accepted, flash) = (now, 4);
        }
        flash = u32::saturating_sub(flash, 1);
        let on = if pressed.is_some() {
            (ticks / 5).is_multiple_of(2)
        } else {
            app.setup.load(std::sync::atomic::Ordering::Relaxed) != (flash > 0)
        };
        set(&mut led, on)?;
        sleep(TICK);
    }
}

fn set(led: &mut PinDriver<Output>, on: bool) -> anyhow::Result<()> {
    if on == LED_ON_LOW {
        led.set_low()?
    } else {
        led.set_high()?
    }
    Ok(())
}
