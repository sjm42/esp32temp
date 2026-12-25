//! Everything that needs the chip.

mod app;
mod edges;
mod esphome;
mod http;
mod mqtt;
mod mqtt_client;
mod panel;
mod radio;
mod snooper;
mod update;
mod wifi;

use std::{
    ffi::CStr,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::Duration,
};

use esp_idf_hal::{
    gpio::{PinDriver, Pull},
    peripherals::Peripherals,
    spi::{SpiDeviceDriver, SpiDriver, SpiDriverConfig, config},
    task::thread::ThreadSpawnConfiguration,
    units::Hertz,
};
use log::info;

use self::{app::App, edges::Edges, radio::Radio, snooper::Snooper};

/// Runs until the settings or an update ask for a restart.
pub fn run() -> anyhow::Result<()> {
    let app = Arc::new(App::new()?);
    info!("esp32auriol {} {}", env!("CARGO_PKG_VERSION"), app.hostname());

    let peripherals = Peripherals::take()?;
    let pins = peripherals.pins;
    // Same wiring as esp32multical21. GDO2 is not connected.
    let (sck, mosi, miso, cs, gdo0) = (pins.gpio4, pins.gpio6, pins.gpio5, pins.gpio7, pins.gpio10);
    let spi = peripherals.spi2;
    let receiver = app.clone();
    spawn(c"radio", 12 * 1024, move || {
        let driver = SpiDriver::new(spi, sck, mosi, Some(miso), &SpiDriverConfig::new())?;
        let spi = SpiDeviceDriver::new(&driver, Some(cs), &config::Config::new().baudrate(Hertz(4_000_000)))?;
        let radio = Radio::new(spi)?;
        let edges = Edges::new(PinDriver::input(gdo0.degrade_input(), Pull::Floating)?)?;
        Snooper::new(receiver, radio, edges).run()
    })?;

    let button = PinDriver::input(pins.gpio9.degrade_input(), Pull::Up)?;
    let led = PinDriver::output(pins.gpio8.degrade_output())?;
    let panel = app.clone();
    spawn(c"panel", 4 * 1024, move || panel::run(&panel, &button, led))?;

    let (modem, wifi) = (peripherals.modem, app.clone());
    spawn(c"wifi", 8 * 1024, move || wifi::run(modem, &wifi))?;
    let http = app.clone();
    spawn(c"http", 24 * 1024, move || http::run(http))?;
    let mqtt = app.clone();
    spawn(c"mqtt", 8 * 1024, move || mqtt::run(&mqtt))?;

    while !app.restart_due() {
        thread::sleep(Duration::from_millis(200));
    }
    info!("Restarting");
    // main waits a little and restarts.
    Ok(())
}

/// Name and FreeRTOS handle of each task started here. They never end, so the handles stay valid.
static TASKS: Mutex<Vec<(&str, usize)>> = Mutex::new(Vec::new());

/// The least stack each task ever had left, in bytes.
fn unused_stacks() -> Vec<(&'static str, u32)> {
    let tasks = TASKS.lock().unwrap_or_else(PoisonError::into_inner);
    tasks
        .iter()
        .map(|(name, task)| (*name, unsafe { esp_idf_sys::uxTaskGetStackHighWaterMark(*task as _) }))
        .collect()
}

/// Runs a part of the firmware on its own task, for good. If it ends, the device restarts.
fn spawn(
    name: &'static CStr,
    stack: usize,
    work: impl FnOnce() -> anyhow::Result<()> + Send + 'static,
) -> anyhow::Result<()> {
    spawn_once(name, stack, move || {
        let task = unsafe { esp_idf_sys::xTaskGetCurrentTaskHandle() } as usize;
        TASKS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((name.to_str().unwrap_or("?"), task));
        let end = work();
        log::error!("Task {name:?} ended: {end:?}. Rebooting...");
        thread::sleep(Duration::from_secs(3));
        esp_idf_hal::reset::restart();
    })
}

/// Runs work that ends on a task of its own.
fn spawn_once(name: &'static CStr, stack: usize, work: impl FnOnce() + Send + 'static) -> anyhow::Result<()> {
    ThreadSpawnConfiguration {
        name: Some(name),
        stack_size: stack,
        ..Default::default()
    }
    .set()?;
    let spawned = thread::Builder::new().stack_size(stack).spawn(work);
    ThreadSpawnConfiguration::default().set()?;
    spawned?;
    Ok(())
}
