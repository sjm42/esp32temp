//! Sends the readings of the sensors that this device acts as.

use std::{sync::Arc, thread::sleep, time::Duration};

use esp32temp::transmit::encode;
use log::{info, warn};

use super::{
    app::{App, uptime_ms},
    radio::Radio,
};

pub fn run(app: &Arc<App>, mut radio: Radio) -> anyhow::Result<()> {
    radio.prepare_to_send()?;
    info!("Transmitting: waiting for values");
    loop {
        let (expired, next) = app.with_schedule(|s| (s.expire(uptime_ms()), s.due(uptime_ms())));
        for id in expired {
            warn!("{id}: no new value for a long time, not sent any more");
        }
        if let Some(next) = next {
            match encode(next.id, &next.measured) {
                Ok(signal) => {
                    radio.send(&signal)?;
                    info!("SENT {} temp {:.1} C", next.id, next.measured.celsius());
                }
                Err(e) => warn!("{}: {e}", next.id),
            }
        }
        sleep(Duration::from_millis(10));
    }
}
