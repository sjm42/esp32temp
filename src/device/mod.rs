//! Everything that needs the chip.

mod app;
mod board;
mod console;
mod crash;
mod edges;
mod esphome;
mod http;
pub mod logging;
mod mqtt;
mod mqtt_client;
mod onewire;
mod panel;
mod radio;
mod snooper;
mod transmitter;
mod update;
mod wifi;
mod wired;

use std::{
    ffi::CStr,
    sync::{Arc, Mutex, PoisonError, atomic::Ordering::Relaxed, mpsc},
    thread,
    time::Duration,
};

use esp_idf_hal::{
    gpio::{Pin, PinDriver, Pull},
    peripherals::Peripherals,
    reset::ResetReason,
    spi::{SPI2, SpiDeviceDriver, SpiDriver, SpiDriverConfig, config},
    task::thread::ThreadSpawnConfiguration,
    units::Hertz,
};
use log::{info, warn};

use self::{
    app::App,
    board::{Board, RadioPins},
    console::Console,
    edges::Edges,
    radio::Radio,
    snooper::Snooper,
};

/// Runs until the settings or an update ask for a restart.
pub fn run() -> anyhow::Result<()> {
    let (keys, key_input) = mpsc::channel();
    let app = Arc::new(App::new(keys)?);
    info!(
        "esp32temp {} {}, started after {:?}",
        env!("CARGO_PKG_VERSION"),
        app.hostname(),
        ResetReason::get()
    );
    crash::install();
    if let Some(note) = crash::before() {
        warn!("Before the restart: {note}");
    }

    let peripherals = Peripherals::take()?;
    let mut board = Board::new(peripherals.pins);
    let mut wired_pins = board.wired_pins();
    if app.with_settings(|s| s.radio) {
        let (spi, pins, receiver) = (peripherals.spi2, board.radio, app.clone());
        spawn(c"radio", 12 * 1024, move || run_radio(spi, pins, receiver, key_input))?;
    } else {
        info!("Radio: off in the settings");
        drop(key_input);
        wired_pins.extend(board.radio.into_wired());
    }
    wired_pins.sort_by_key(|pin| pin.pin());
    app.set_wired_gpios(wired_pins.iter().map(|pin| pin.pin()).collect());
    let wired = app.clone();
    spawn(c"wired", 5 * 1024, move || wired::run(&wired, wired_pins))?;

    let button = PinDriver::input(board.button, Pull::Up)?;
    let led = PinDriver::output(board.led)?;
    let panel = app.clone();
    spawn(c"panel", 4 * 1024, move || panel::run(&panel, &button, led))?;

    let (modem, wifi) = (peripherals.modem, app.clone());
    spawn(c"wifi", 8 * 1024, move || wifi::run(modem, &wifi))?;
    let http = app.clone();
    spawn(c"http", 24 * 1024, move || http::run(http))?;
    let mqtt = app.clone();
    spawn(c"mqtt", 8 * 1024, move || mqtt::run(&mqtt))?;

    let mut console = Console::default();
    while !app.restart_due() {
        console.poll(&app);
        thread::sleep(Duration::from_millis(20));
    }
    info!("Restarting");
    // main waits a little and restarts.
    Ok(())
}

fn run_radio(spi: SPI2, pins: RadioPins, app: Arc<App>, keys: mpsc::Receiver<u8>) -> anyhow::Result<()> {
    let driver = SpiDriver::new(spi, pins.sck, pins.mosi, Some(pins.miso), &SpiDriverConfig::new())?;
    let config = config::Config::new().baudrate(Hertz(4_000_000));
    let mut radio = Radio::new(SpiDeviceDriver::new(&driver, Some(pins.cs), &config)?);
    let mut warned = false;
    while let Err(e) = radio.start() {
        // The rest works without it.
        if !std::mem::replace(&mut warned, true) {
            warn!("Radio: {e:#}. Trying again every 10 s. Without a CC1101, turn the radio off in the settings");
        }
        thread::sleep(Duration::from_secs(10));
    }
    app.radio_found.store(true, Relaxed);
    if app.with_settings(|s| s.transmit) {
        // Keys then find no receiver.
        drop(keys);
        return transmitter::run(&app, radio);
    }
    let edges = Edges::new(PinDriver::input(pins.gdo0, Pull::Floating)?)?;
    Snooper::new(app, radio, edges, keys).run()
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
