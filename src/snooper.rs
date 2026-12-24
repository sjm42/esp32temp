use std::time::{Duration, Instant};

use esp_idf_hal::{
    delay::Ets,
    gpio::{PinDriver, Pull},
    peripherals::Peripherals,
    spi::{SpiDeviceDriver, SpiDriver, SpiDriverConfig, config},
    units::Hertz,
};
use esp32auriol::decoder::{Burst, BurstDecoder, Deglitch, RawBurst, Reading, Span};
use log::{info, warn};

use crate::{
    edges::Edges,
    radio::{CENTER_HZ, Radio},
};

const HELP: &str = "keys: s scan, r raw bursts, u unfiltered raw, d decode, ? status";

const SCAN_FIRST_HZ: u32 = 433_050_000;
const SCAN_LAST_HZ: u32 = 434_790_000;
const SCAN_STEPS: usize = 36;
const SCAN_DWELL: Duration = Duration::from_millis(3);
const SCAN_REPORT: Duration = Duration::from_secs(10);

const STATUS_EVERY: Duration = Duration::from_secs(30);
/// No edges for this long: nothing more belongs to the current burst.
const QUIET: Duration = Duration::from_millis(300);
/// Unfiltered spans printed per second. Noise makes far more than anyone can read.
const UNFILTERED_PER_S: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Scan,
    Raw,
    Unfiltered,
    Decode,
}

pub fn run() -> anyhow::Result<()> {
    let peripherals = Peripherals::take()?;
    let pins = peripherals.pins;
    // Same wiring as esp32multical21. GDO2 is not connected.
    let (sck, mosi, miso, cs, gdo0) = (pins.gpio4, pins.gpio6, pins.gpio5, pins.gpio7, pins.gpio10);
    let driver = SpiDriver::new(peripherals.spi2, sck, mosi, Some(miso), &SpiDriverConfig::new())?;
    let spi = SpiDeviceDriver::new(&driver, Some(cs), &config::Config::new().baudrate(Hertz(4_000_000)))?;

    info!("esp32auriol {}", env!("CARGO_PKG_VERSION"));
    let radio = Radio::new(spi)?;
    let edges = Edges::new(PinDriver::input(gdo0.degrade_input(), Pull::Floating)?)?;
    let mut snooper = Snooper {
        radio,
        edges,
        mode: Mode::Decode,
        deglitch: Deglitch::default(),
        decoder: BurstDecoder::default(),
        raw: RawBurst::default(),
        peak_dbm: i16::MIN,
        status_peak_dbm: i16::MIN,
        last_edge: Instant::now(),
        window: Instant::now(),
        printed: 0,
        last_burst: None,
        key: None,
    };
    println!("{HELP}");
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?
        .block_on(snooper.run())
}

struct Snooper<'a> {
    radio: Radio<'a>,
    edges: Edges<'a>,
    mode: Mode,
    deglitch: Deglitch,
    decoder: BurstDecoder,
    raw: RawBurst,
    /// Strongest signal while the current burst was received.
    peak_dbm: i16,
    /// Strongest signal since the last status line.
    status_peak_dbm: i16,
    last_edge: Instant,
    /// Start of the current second and the unfiltered spans printed in it.
    window: Instant,
    printed: usize,
    last_burst: Option<Instant>,
    /// A key that ended a scan and is still to be handled.
    key: Option<u8>,
}

impl Snooper<'_> {
    async fn run(&mut self) -> anyhow::Result<()> {
        self.enter(Mode::Decode)?;
        let mut last_status = Instant::now();
        let mut last_edges = Edges::counts().0;
        loop {
            if let Some(key) = self.key.take().or_else(read_key) {
                match key {
                    b's' => self.enter(Mode::Scan)?,
                    b'r' => self.enter(Mode::Raw)?,
                    b'u' => self.enter(Mode::Unfiltered)?,
                    b'd' => self.enter(Mode::Decode)?,
                    b'?' => println!("mode {:?}. {HELP}", self.mode),
                    b'\r' | b'\n' => {}
                    _ => println!("{HELP}"),
                }
            }
            if self.mode == Mode::Scan {
                self.scan().await?;
                continue;
            }
            self.receive()?;
            if last_status.elapsed() >= STATUS_EVERY {
                let (edges, lost) = Edges::counts();
                let rate = edges.wrapping_sub(last_edges) as f32 / last_status.elapsed().as_secs_f32();
                info!(
                    "{:?}: {rate:.0} edges/s, {lost} lost, peak RSSI {} dBm",
                    self.mode,
                    std::mem::replace(&mut self.status_peak_dbm, i16::MIN)
                );
                (last_status, last_edges) = (Instant::now(), edges);
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }

    fn enter(&mut self, mode: Mode) -> anyhow::Result<()> {
        info!("Mode: {mode:?}");
        self.mode = mode;
        self.deglitch = Deglitch::default();
        self.decoder = BurstDecoder::default();
        self.raw = RawBurst::default();
        self.radio.receive(CENTER_HZ)?;
        self.edges.enable(mode != Mode::Scan)
    }

    fn receive(&mut self) -> anyhow::Result<()> {
        let dbm = self.radio.rssi_dbm()?;
        self.status_peak_dbm = self.status_peak_dbm.max(dbm);
        if self.decoder.receiving() {
            self.peak_dbm = self.peak_dbm.max(dbm);
        }
        while let Some(span) = self.edges.next() {
            self.last_edge = Instant::now();
            if self.mode == Mode::Unfiltered {
                self.print_unfiltered(span);
            } else if let Some(span) = self.deglitch.push(span) {
                self.handle(span);
            }
        }
        if self.last_edge.elapsed() > QUIET {
            self.last_edge = Instant::now();
            if let Some(span) = self.deglitch.flush() {
                self.handle(span);
            }
            if let Some(spans) = self.raw.flush() {
                self.print_raw(&spans);
            }
            if let Some(burst) = self.decoder.flush() {
                self.print_burst(&burst);
            }
        }
        Ok(())
    }

    fn handle(&mut self, span: Span) {
        if self.mode == Mode::Raw
            && let Some(spans) = self.raw.push(span)
        {
            self.print_raw(&spans);
        }
        // The decoder also runs in raw mode, for the signal strength and as a cross-check.
        if let Some(burst) = self.decoder.push(span) {
            self.print_burst(&burst);
        }
    }

    fn print_burst(&mut self, burst: &Burst) {
        let Some((bits, repeats)) = burst.best() else { return };
        let peak = std::mem::replace(&mut self.peak_dbm, i16::MIN);
        let result = Reading::accept(bits, repeats);
        // Noise now and then looks like one short packet. It is only worth a line in raw mode.
        if repeats < 2 && result.is_err() && self.mode == Mode::Decode {
            return;
        }
        let since = self
            .last_burst
            .replace(Instant::now())
            .map(|t| t.elapsed().as_secs_f32());
        info!(
            "burst: {repeats}/{} packets match, {bits}, peak {peak} dBm, {:.1} s after the previous",
            burst.packets.len(),
            since.unwrap_or(0.0)
        );
        match result {
            Ok(reading) => info!("ACCEPTED {reading}"),
            Err(reason) => warn!("REJECTED: {reason}"),
        }
        for other in burst.packets.iter().filter(|p| **p != bits) {
            println!("    differs: {other}");
        }
    }

    fn print_raw(&self, spans: &[Span]) {
        let total: u32 = spans.iter().map(|s| s.us).sum();
        info!("raw burst: {} spans, {} ms, as pulse/gap us", spans.len(), total / 1000);
        let mut line = String::from("   ");
        for pair in spans.chunks(2) {
            let gap = pair.get(1).map_or(0, |s| s.us);
            line += &format!(" {}/{gap}", pair[0].us);
            // One line per packet.
            if gap >= 3000 {
                println!("{line}");
                line.truncate(3);
            }
        }
        println!("{line}");
    }

    fn print_unfiltered(&mut self, span: Span) {
        if self.window.elapsed() >= Duration::from_secs(1) {
            println!();
            (self.window, self.printed) = (Instant::now(), 0);
        }
        if self.printed < UNFILTERED_PER_S {
            self.printed += 1;
            print!("{}{} ", if span.high { '+' } else { '-' }, span.us);
        }
    }

    /// Sweeps the band until the next report, then prints the peaks of that period.
    async fn scan(&mut self) -> anyhow::Result<()> {
        let mut peaks = [i16::MIN; SCAN_STEPS];
        let started = Instant::now();
        let mut sweeps = 0;
        while started.elapsed() < SCAN_REPORT {
            for (step, peak) in peaks.iter_mut().enumerate() {
                self.radio.receive(scan_hz(step))?;
                Ets::delay_us(300); // let the gain control and RSSI settle
                let dwell = Instant::now();
                while dwell.elapsed() < SCAN_DWELL {
                    *peak = (*peak).max(self.radio.rssi_dbm()?);
                }
            }
            sweeps += 1;
            // Gives the idle task time and lets a key end the scan at once.
            tokio::time::sleep(Duration::from_millis(1)).await;
            self.key = read_key();
            if self.key.is_some() {
                return Ok(());
            }
        }
        info!("scan: {sweeps} sweeps, peak RSSI per step");
        for (step, dbm) in peaks.iter().enumerate() {
            let bar = "#".repeat(((dbm + 110).max(0) / 2) as usize);
            println!("  {:.3} MHz {dbm:4} dBm {bar}", scan_hz(step) as f32 / 1e6);
        }
        Ok(())
    }
}

fn scan_hz(step: usize) -> u32 {
    SCAN_FIRST_HZ + (SCAN_LAST_HZ - SCAN_FIRST_HZ) / (SCAN_STEPS as u32 - 1) * step as u32
}

/// The console does not block: without input, the read fails with EWOULDBLOCK.
fn read_key() -> Option<u8> {
    let mut key = 0u8;
    let n = unsafe { esp_idf_sys::read(0, (&raw mut key).cast(), 1) };
    (n == 1).then_some(key)
}
