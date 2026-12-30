//! Sends the readings of the sensors that this device acts as.

use std::{sync::Arc, thread::sleep, time::Duration};

use esp32temp::transmit::{PAUSE_MS, Schedule, encode};
use log::{info, warn};

use super::{
    app::{App, uptime_ms},
    crash,
    radio::Radio,
};

unsafe extern "C" {
    // Missing in the bindings
    fn esp_rtc_get_time_us() -> u64;
}

/// Runs through restarts, but not power cuts. Not as accurate as the uptime, so it is used only for the time in between.
fn rtc_ms() -> i64 {
    (unsafe { esp_rtc_get_time_us() } / 1000) as i64
}

fn now_ms() -> i64 {
    uptime_ms() as i64
}

pub fn run(app: &Arc<App>, mut radio: Radio) -> anyhow::Result<()> {
    radio.prepare_to_send()?;
    if let Some(kept) = Schedule::restore(&crash::take_schedule(), now_ms(), rtc_ms()) {
        for s in kept.list() {
            let next = (s.due_ms - now_ms()) as f64 / 1000.0;
            info!("Transmitting: {} goes on in {next:.1} s", s.id);
        }
        app.with_schedule(|s| {
            // Values that came while the radio was started are newer.
            for new in std::mem::replace(s, kept).list() {
                let _ = s.set(new.id, new.value, now_ms());
            }
        });
    }
    info!("Transmitting: waiting for values");
    let mut kept_at = 0;
    loop {
        let (expired, next) = app.with_schedule(|s| (s.expire(now_ms()), s.due(now_ms())));
        for id in expired {
            warn!("{id}: no new value for a long time, not sent any more");
        }
        if let Some(next) = next {
            match encode(next.id, &next.value.measured) {
                Ok(signal) => {
                    radio.send(&signal)?;
                    info!("SENT {} temp {:.1} C", next.id, next.value.measured.celsius());
                    sleep(Duration::from_millis(PAUSE_MS.into()));
                }
                Err(e) => warn!("{}: {e}", next.id),
            }
        }
        // Often, as the clock for the time in between is not very accurate. It is RAM, which does not wear.
        if now_ms() - kept_at >= 1000 {
            kept_at = now_ms();
            if let Some(saved) = app.with_schedule(|s| s.save(now_ms(), rtc_ms())) {
                crash::keep_schedule(&saved);
            }
        }
        sleep(Duration::from_millis(10));
    }
}
