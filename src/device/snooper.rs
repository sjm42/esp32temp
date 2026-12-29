//! The receive loop and its modes.

use std::{
    sync::{Arc, mpsc::Receiver},
    thread::sleep,
    time::{Duration, Instant},
};

use esp_idf_hal::delay::Ets;
use esp32temp::{
    decoder::{Burst, BurstDecoder, Deglitch, RawBurst, Span},
    fsk::{EMAX_BITS, FskDecoder},
    registry::Reception,
};
use log::{info, warn};

use super::{
    app::{App, uptime_s, utc},
    edges::Edges,
    radio::Radio,
};

const HELP: &str =
    "keys: s scan, r raw bursts, u unfiltered raw, f FSK raw, d decode, ? status, or settings as one line of JSON";

const SCAN_FIRST_HZ: u32 = 433_050_000;
const SCAN_LAST_HZ: u32 = 434_790_000;
const SCAN_STEPS: usize = 36;
const SCAN_DWELL: Duration = Duration::from_millis(3);
const SCAN_REPORT: Duration = Duration::from_secs(10);

/// A steady signal stronger than this may be an FSK sensor.
const CARRIER_DBM: i16 = -80;
/// Rounds of the main loop, of 2 ms or more, that it must last. An OOK pulse is over in 1 ms.
const CARRIER_ROUNDS: u32 = 3;
/// All three copies take 110 ms.
const FSK_LONGEST: Duration = Duration::from_millis(150);
/// What is recorded in FSK mode, up to so many spans.
const FSK_CARRIER_DBM: i16 = -66;
const FSK_SPANS: usize = 1500;

const STATUS_EVERY: Duration = Duration::from_secs(30);
/// No edges for this long: nothing more belongs to the current burst.
const QUIET: Duration = Duration::from_millis(300);
/// Unfiltered spans printed per second. Enough for a whole transmission with noise in it.
const UNFILTERED_PER_S: usize = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Scan,
    Raw,
    Unfiltered,
    Fsk,
    Decode,
}

/// A noise filter and the decoder for what it lets through. Each chain receives everything.
struct Chain {
    deglitch: Deglitch,
    decoder: BurstDecoder,
    /// Strongest signal while the current burst was received.
    peak_dbm: i16,
}

impl Chain {
    fn all() -> [Self; 2] {
        [
            (Deglitch::slow(), BurstDecoder::gaps()),
            (Deglitch::fast(), BurstDecoder::pulses()),
        ]
        .map(|(deglitch, decoder)| Self {
            deglitch,
            decoder,
            peak_dbm: i16::MIN,
        })
    }
}

pub struct Snooper<'a> {
    app: Arc<App>,
    radio: Radio<'a>,
    edges: Edges<'a>,
    mode: Mode,
    chains: [Chain; 2],
    raw: RawBurst,
    /// Strongest signal since the last status line.
    status_peak_dbm: i16,
    last_edge: Instant,
    /// Whether the receiver output is high, and for how many rounds it has been without a break, with a strong signal.
    high: bool,
    carrier: u32,
    /// Start of the current second and the unfiltered spans printed in it.
    window: Instant,
    printed: usize,
    /// The line being put together in that mode.
    unfiltered: String,
    /// The FSK transmission being received.
    fsk: Vec<Span>,
    last_burst: Option<Instant>,
    /// Keys typed on the USB console.
    keys: Receiver<u8>,
}

impl<'a> Snooper<'a> {
    pub fn new(app: Arc<App>, radio: Radio<'a>, edges: Edges<'a>, keys: Receiver<u8>) -> Self {
        Self {
            app,
            radio,
            edges,
            mode: Mode::Decode,
            chains: Chain::all(),
            raw: RawBurst::default(),
            status_peak_dbm: i16::MIN,
            last_edge: Instant::now(),
            high: false,
            carrier: 0,
            window: Instant::now(),
            printed: 0,
            unfiltered: String::new(),
            fsk: Vec::new(),
            last_burst: None,
            keys,
        }
    }

    pub fn run(&mut self) -> anyhow::Result<()> {
        info!("{HELP}");
        self.enter(Mode::Decode)?;
        let mut last_status = Instant::now();
        let mut last_edges = Edges::counts().0;
        loop {
            self.console()?;
            if self.mode == Mode::Scan {
                self.scan()?;
                continue;
            }
            if self.mode == Mode::Fsk {
                self.record_fsk()?;
            } else {
                self.receive()?;
            }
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
            sleep(Duration::from_millis(2));
        }
    }

    /// Handles what was typed. Returns whether there was anything.
    fn console(&mut self) -> anyhow::Result<bool> {
        let mut any = false;
        while let Ok(key) = self.keys.try_recv() {
            any = true;
            match key {
                b's' => self.enter(Mode::Scan)?,
                b'r' => self.enter(Mode::Raw)?,
                b'u' => self.enter(Mode::Unfiltered)?,
                b'f' => self.enter(Mode::Fsk)?,
                b'd' => self.enter(Mode::Decode)?,
                b'?' => info!("mode {:?}. {HELP}", self.mode),
                _ => info!("{HELP}"),
            }
        }
        Ok(any)
    }

    fn enter(&mut self, mode: Mode) -> anyhow::Result<()> {
        info!("Mode: {mode:?}");
        self.enter_quietly(mode)
    }

    fn enter_quietly(&mut self, mode: Mode) -> anyhow::Result<()> {
        self.mode = mode;
        (self.high, self.carrier) = (false, 0);
        self.chains = Chain::all();
        self.raw = RawBurst::default();
        self.radio.modulation(mode == Mode::Fsk)?;
        self.fsk.clear();
        self.edges.enable(mode != Mode::Scan)
    }

    fn receive(&mut self) -> anyhow::Result<()> {
        let dbm = self.radio.rssi_dbm()?;
        self.status_peak_dbm = self.status_peak_dbm.max(dbm);
        for chain in &mut self.chains {
            if chain.decoder.receiving() {
                chain.peak_dbm = chain.peak_dbm.max(dbm);
            } else if chain.decoder.idle() {
                // A false start, such as from a sensor for the other chain, was not the start of the next burst.
                chain.peak_dbm = i16::MIN;
            }
        }
        self.carrier = if self.high && dbm > CARRIER_DBM {
            self.carrier + 1
        } else {
            0
        };
        while let Some(span) = self.edges.next() {
            self.last_edge = Instant::now();
            // The next span has the other level.
            self.high = !span.high;
            self.carrier = 0;
            if self.mode == Mode::Unfiltered {
                self.print_unfiltered(span);
            }
            for i in 0..self.chains.len() {
                if let Some(span) = self.chains[i].deglitch.push(span) {
                    self.handle(i, span);
                }
            }
        }
        if self.carrier >= CARRIER_ROUNDS && self.mode == Mode::Decode {
            return self.receive_fsk();
        }
        if self.last_edge.elapsed() > QUIET {
            self.last_edge = Instant::now();
            for i in 0..self.chains.len() {
                if let Some(span) = self.chains[i].deglitch.flush() {
                    self.handle(i, span);
                }
                if let Some(burst) = self.chains[i].decoder.flush() {
                    self.end_burst(i, &burst);
                }
            }
            if let Some(spans) = self.raw.flush() {
                self.print_raw(&spans);
            }
        }
        Ok(())
    }

    /// Receives the rest of what may be an FSK transmission. Its copies are the same, so missing the start does not matter.
    fn receive_fsk(&mut self) -> anyhow::Result<()> {
        self.radio.modulation(true)?;
        self.edges.enable(true)?;
        let started = Instant::now();
        let mut decoder = FskDecoder::default();
        let mut peak = i16::MIN;
        let mut silent = 0;
        while silent < 2 && started.elapsed() < FSK_LONGEST {
            sleep(Duration::from_millis(2));
            let dbm = self.radio.rssi_dbm()?;
            peak = peak.max(dbm);
            silent = if dbm > CARRIER_DBM { 0 } else { silent + 1 };
            while let Some(span) = self.edges.next() {
                decoder.push(span);
            }
        }
        self.enter_quietly(self.mode)?;
        if let Some(burst) = decoder.take() {
            self.print_burst(peak, &burst);
        }
        Ok(())
    }

    /// Prints what is received while there is a carrier.
    fn record_fsk(&mut self) -> anyhow::Result<()> {
        let dbm = self.radio.rssi_dbm()?;
        self.status_peak_dbm = self.status_peak_dbm.max(dbm);
        let carrier = dbm > FSK_CARRIER_DBM;
        while let Some(span) = self.edges.next() {
            if carrier && self.fsk.len() < FSK_SPANS {
                self.fsk.push(span);
            }
        }
        if carrier || self.fsk.is_empty() {
            return Ok(());
        }
        let spans = std::mem::take(&mut self.fsk);
        info!(
            "FSK: {} spans, {} us",
            spans.len(),
            spans.iter().map(|s| s.us).sum::<u32>()
        );
        for line in spans.chunks(100) {
            let text: String = line
                .iter()
                .map(|s| format!("{}{} ", if s.high { '+' } else { '-' }, s.us))
                .collect();
            info!("{text}");
        }
        Ok(())
    }

    fn handle(&mut self, chain: usize, span: Span) {
        // Only what the first filter lets through is printed.
        if self.mode == Mode::Raw
            && chain == 0
            && let Some(spans) = self.raw.push(span)
        {
            self.print_raw(&spans);
        }
        // The decoder also runs in raw mode, for the signal strength and as a cross-check.
        if let Some(burst) = self.chains[chain].decoder.push(span) {
            self.end_burst(chain, &burst);
        }
    }

    fn end_burst(&mut self, chain: usize, burst: &Burst) {
        let peak = std::mem::replace(&mut self.chains[chain].peak_dbm, i16::MIN);
        self.print_burst(peak, burst);
    }

    fn print_burst(&mut self, peak: i16, burst: &Burst) {
        let Some((bits, repeats)) = burst.best() else { return };
        // Noise now and then looks like one short packet. It is only worth a line in raw mode.
        if repeats < 2 && !matches!(bits.len, 36 | 37 | EMAX_BITS) && self.mode != Mode::Raw {
            return;
        }
        let reception = Reception {
            at_s: uptime_s(),
            utc: utc(),
            bits,
            repeats,
            copies: burst.packets.len(),
            dbm: peak,
        };
        let result = self.app.with_registry(|registry, _| registry.record(reception));
        let now = Instant::now();
        let gap = self.last_burst.replace(now).map_or(0.0, |t| (now - t).as_secs_f32());
        info!(
            "burst: {repeats}/{} packets match, {bits}, peak {peak} dBm, {gap:.1} s after the previous",
            burst.packets.len()
        );
        match result {
            Ok(reading) => info!("ACCEPTED {reading}"),
            Err(reason) => warn!("REJECTED: {reason}"),
        }
        for other in burst.packets.iter().filter(|p| **p != bits) {
            info!("    differs: {other}");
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
                info!("{line}");
                line.truncate(3);
            }
        }
        info!("{line}");
    }

    fn print_unfiltered(&mut self, span: Span) {
        let second_over = self.window.elapsed() >= Duration::from_secs(1);
        if second_over || self.unfiltered.len() > 1000 {
            info!("{}", self.unfiltered);
            self.unfiltered.clear();
        }
        if second_over {
            (self.window, self.printed) = (Instant::now(), 0);
        }
        if self.printed < UNFILTERED_PER_S {
            self.printed += 1;
            self.unfiltered += &format!("{}{} ", if span.high { '+' } else { '-' }, span.us);
        }
    }

    /// Sweeps the band until the next report, then prints the peaks of that period.
    fn scan(&mut self) -> anyhow::Result<()> {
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
            // Gives other tasks time and lets a key end the scan at once.
            sleep(Duration::from_millis(1));
            if self.console()? {
                return Ok(());
            }
        }
        info!("scan: {sweeps} sweeps, peak RSSI per step");
        for (step, dbm) in peaks.iter().enumerate() {
            let bar = "#".repeat(((dbm + 110).max(0) / 2) as usize);
            info!("  {:.3} MHz {dbm:4} dBm {bar}", scan_hz(step) as f32 / 1e6);
        }
        Ok(())
    }
}

fn scan_hz(step: usize) -> u32 {
    SCAN_FIRST_HZ + (SCAN_LAST_HZ - SCAN_FIRST_HZ) / (SCAN_STEPS as u32 - 1) * step as u32
}
