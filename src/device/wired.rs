//! Reads the DS18B20 sensors on all pins that are free for them.

use std::{
    thread::sleep,
    time::{Duration, Instant},
};

use anyhow::anyhow;
use esp_idf_hal::gpio::{AnyIOPin, Pin};
use esp_idf_sys as sys;
use esp32temp::{
    ds18b20::{CONVERSION_MS, CONVERT, FAMILY, READ_SCRATCHPAD, RESOLUTION, Scratchpad, WRITE_SCRATCHPAD, temperature},
    sensor::SensorId,
};
use log::{info, warn};

use super::{
    app::{App, uptime_s, utc},
    onewire::Bus,
};

struct Pinned {
    pin: AnyIOPin<'static>,
    /// Every sensor found on this pin since the start.
    roms: Vec<u64>,
}

pub fn run(app: &App, pins: Vec<AnyIOPin<'static>>) -> anyhow::Result<()> {
    let mut pins: Vec<_> = pins.into_iter().map(|pin| Pinned { pin, roms: Vec::new() }).collect();
    // It warns at each search of a pin with nothing connected.
    unsafe { sys::esp_log_level_set(c"1-wire.device".as_ptr(), sys::esp_log_level_t_ESP_LOG_ERROR) };
    loop {
        let started = Instant::now();
        for pinned in &mut pins {
            let gpio = pinned.pin.pin();
            if let Err(e) = read_all(app, pinned, gpio) {
                warn!("GPIO{gpio}: 1-Wire error: {e:#}");
            }
        }
        // The interval may change meanwhile.
        while started.elapsed() < Duration::from_secs(app.with_settings(|s| s.wired.interval_s).into()) {
            sleep(Duration::from_millis(250));
        }
    }
}

fn read_all(app: &App, pinned: &mut Pinned, gpio: u8) -> anyhow::Result<()> {
    let bus = Bus::new(&mut pinned.pin)?;
    // Searching each time finds sensors connected later. One that is known is read even if the search misses it.
    match bus.search() {
        Ok(found) => {
            for rom in found {
                if rom as u8 == FAMILY && !pinned.roms.contains(&rom) {
                    info!("GPIO{gpio}: found DS18B20 {}", SensorId::from_rom(rom));
                    pinned.roms.push(rom);
                }
            }
        }
        Err(e) => warn!("GPIO{gpio}: 1-Wire search failed: {e}"),
    }
    let retries = app.with_settings(|s| s.wired.retries);
    for rom in &pinned.roms {
        let id = SensorId::from_rom(*rom);
        match measure(&bus, *rom, retries) {
            Ok(value) => {
                info!("GPIO{gpio}: DS18B20 {id} {:.2} C", f32::from(value) / 100.0);
                app.with_registry(|r, _| r.record_wired(id, gpio, value, uptime_s(), utc()));
            }
            Err(e) => warn!("GPIO{gpio}: DS18B20 {id} cannot be read: {e:#}"),
        }
    }
    Ok(())
}

/// One at a time, so that the internal pull-up can supply sensors without a power wire as far as it is able to.
fn measure(bus: &Bus, rom: u64, retries: u32) -> anyhow::Result<i16> {
    let mut attempt = 0;
    loop {
        match try_measure(bus, rom) {
            Err(_) if attempt < retries => attempt += 1,
            result => return result,
        }
        sleep(Duration::from_millis(100));
    }
}

fn try_measure(bus: &Bus, rom: u64) -> anyhow::Result<i16> {
    let old = scratchpad(bus, rom)?;
    if old[4] != RESOLUTION {
        // Keeps the alarm limits, which some use to store data.
        bus.send(rom, &[WRITE_SCRATCHPAD, old[2], old[3], RESOLUTION])?;
    }
    bus.send(rom, &[CONVERT])?;
    sleep(Duration::from_millis(CONVERSION_MS));
    temperature(&scratchpad(bus, rom)?).map_err(|e| anyhow!(e))
}

fn scratchpad(bus: &Bus, rom: u64) -> anyhow::Result<Scratchpad> {
    bus.send(rom, &[READ_SCRATCHPAD])?;
    let data = bus.read()?;
    temperature(&data).map_err(|e| anyhow!(e))?;
    Ok(data)
}
