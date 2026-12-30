//! OOK decoder, for bits in the gaps between pulses or in the length of the pulses. No hardware dependencies.
//!
//! edges -> `Span`s -> `Deglitch` -> `BurstDecoder` -> `Burst` -> `Reading`

use std::fmt;

use crate::{
    fsk::{EMAX_BITS, emax_check},
    sensor::Model,
};

/// Also those of a Nexus, which has the humidity where a Rubicson has its check byte.
pub const RUBICSON_BITS: u32 = 36;
/// The meaning of the last bit is unknown.
pub const AURIOL_BITS: u32 = 37;
/// Without the bit that may follow. The long gaps tell it from the others.
pub const PROLOGUE_BITS: u32 = 36;
/// The last bit has no meaning.
pub const GTWT03_BITS: u32 = 41;
/// As many as a Rubicson.
const NEXUS_BITS: u32 = 36;
/// Those of a Nexus and 16 zeros.
const TWIN_BITS: u32 = 52;
/// The same coding and length as a GT-WT-03. The check byte tells them apart.
pub const BRESSER_BITS: u32 = 41;
pub const MIN_REPEATS: usize = 3;

const MAX_BITS: u32 = 128;
/// Longer than any packet, so a repeat still being received cannot end the burst.
const BURST_END_US: u32 = 200_000;

/// Time the receiver output stayed at one level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub high: bool,
    pub us: u32,
}

/// Removes short false pulses and dropouts: a sliding average with hysteresis.
pub struct Deglitch {
    /// Length of the window in samples, and how many of them must be high to start a pulse or to keep it.
    samples: u32,
    rise: u32,
    keep: u32,
    /// The latest samples, the newest in bit 0.
    window: u32,
    /// Time not sampled yet, less than one sample.
    rest_us: u32,
    high: bool,
    /// Time since the output last changed.
    us: u32,
}

impl Deglitch {
    const SAMPLE_US: u32 = 20;

    /// For pulses of about 500 us, over the last 400 us.
    ///
    /// A weak signal has false pulses of up to some 160 us in its gaps. It takes a high level for 70 % of the window to
    /// start a pulse and a low one for half of it to end the pulse, so pulses come out some 80 us short and gaps that much
    /// longer.
    pub fn slow() -> Self {
        Self::new(20, 14, 11)
    }

    /// For pulses of about 250 us, which `slow` removes, over the last 160 us. Pulses keep their length.
    pub fn fast() -> Self {
        Self::new(8, 5, 4)
    }

    fn new(samples: u32, rise: u32, keep: u32) -> Self {
        Self {
            samples,
            rise,
            keep,
            window: 0,
            rest_us: 0,
            high: false,
            us: 0,
        }
    }

    /// Returns the span that ended, if any. One level cannot change the output more than once.
    pub fn push(&mut self, span: Span) -> Option<Span> {
        let time = self.rest_us.saturating_add(span.us);
        self.rest_us = time % Self::SAMPLE_US;
        let samples = time / Self::SAMPLE_US;
        self.us = self.us.saturating_add(samples * Self::SAMPLE_US);
        let mut ended = None;
        // Once the window is full of one level, more of it changes nothing.
        for n in 1..=samples.min(self.samples) {
            self.window = (self.window << 1 | u32::from(span.high)) & ((1 << self.samples) - 1);
            let high = self.window.count_ones() >= if self.high { self.keep } else { self.rise };
            if high != self.high {
                let since = (samples - n) * Self::SAMPLE_US;
                ended = Some(Span {
                    high: self.high,
                    us: self.us - since,
                });
                (self.high, self.us) = (high, since);
            }
        }
        ended
    }

    pub fn flush(&mut self) -> Option<Span> {
        let last = std::mem::replace(self, Self::new(self.samples, self.rise, self.keep));
        (last.us > 0).then_some(Span {
            high: last.high,
            us: last.us,
        })
    }
}

/// How a sensor sends its bits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Coding {
    /// Pulses of 500 us. A gap of 1 ms is 0, 2 ms is 1 and 4 ms ends the packet. Some sensors send a gap of 1.5 ms before
    /// that one, which also ends it, but with weak batteries it is 1.8 ms: see `Bits::without_separator`.
    #[default]
    ShortGaps,
    /// The same with 2 ms for 0, 4 ms for 1 and 9 ms for the end. As a gap of 2 ms can be a 1 or a 0, both kinds are tried
    /// on everything received.
    LongGaps,
    /// A pulse of 250 us and a gap of 600 us is 0, 530 us and 320 us is 1. Pulses and gaps of 850 us start a packet.
    Pulses,
    /// In the frequency. `FskDecoder` receives it, not `BurstDecoder`.
    Fsk,
}

/// What a pulse and the gap after it mean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Symbol {
    Start,
    Bit(bool),
    /// The last bit, followed by silence.
    LastBit(bool),
    /// The end of the packet, whether it should end here or not.
    End,
}

impl Coding {
    fn symbol(self, pulse_us: u32, gap_us: u32) -> Symbol {
        let bit = match (self, gap_us) {
            (Self::Pulses, _) => return Self::pulse_symbol(pulse_us, gap_us),
            _ if !(250..=900).contains(&pulse_us) => None,
            (Self::ShortGaps, 600..=1350) | (Self::LongGaps, 1500..=2700) => Some(false),
            (Self::ShortGaps, 1750..=2800) | (Self::LongGaps, 3200..=4700) => Some(true),
            _ => None,
        };
        bit.map_or(Symbol::End, Symbol::Bit)
    }

    fn pulse_symbol(pulse_us: u32, gap_us: u32) -> Symbol {
        match (pulse_us, gap_us) {
            (700..=1100, 550..=1050) => Symbol::Start,
            (80..=690, 1100..) => Symbol::LastBit(pulse_us > 390),
            // The sum hardly changes with the signal strength, unlike either length. The pulse is 30 % of it for 0 and 62 %
            // for 1.
            (80..=690, 160..) if (650..=1050).contains(&(pulse_us + gap_us)) => {
                Symbol::Bit(pulse_us * 100 > (pulse_us + gap_us) * 46)
            }
            _ => Symbol::End,
        }
    }
}

/// Bits in the order received, the last one in bit 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Bits {
    pub value: u128,
    pub len: u32,
    pub coding: Coding,
}

impl Bits {
    fn push(&mut self, bit: bool) {
        self.value = self.value << 1 | u128::from(bit);
        self.len += 1;
    }

    /// Whether this is worth keeping, and not noise or a piece of a packet with the other kind of gaps.
    fn plausible(&self) -> bool {
        match self.coding {
            // Zeros with long gaps look like ones, and a temperature of 0 has many.
            Coding::ShortGaps => self.len >= 12 && self.value.count_ones() < self.len,
            // Ones with short gaps look like zeros. There are never this many in a row.
            Coding::LongGaps | Coding::Pulses | Coding::Fsk => self.len >= 24,
        }
    }

    /// Drops the bit that the gap before the end of a Rubicson packet can look like. The check byte tells: an Auriol packet has
    /// as many bits, but its last one is 0.
    fn without_separator(self) -> Self {
        let value = self.value >> 1;
        let separator = self.coding == Coding::ShortGaps
            && self.len == RUBICSON_BITS + 1
            && self.value & 1 == 1
            && value as u8 == rubicson_crc((value >> 8) as u32);
        if separator {
            Self {
                value,
                len: RUBICSON_BITS,
                ..self
            }
        } else {
            self
        }
    }

    pub fn hex(&self) -> String {
        format!("{:0width$X}", self.value, width = self.len.div_ceil(4) as usize)
    }

    pub fn binary(&self) -> String {
        format!("{:0width$b}", self.value, width = self.len as usize)
    }
}

impl fmt::Display for Bits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bits 0x{} {}", self.len, self.hex(), self.binary())
    }
}

/// All packets of one transmission, in the order received.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Burst {
    pub packets: Vec<Bits>,
}

impl Burst {
    /// The most frequent packet and how often it occurred. The first one wins a tie.
    pub fn best(&self) -> Option<(Bits, usize)> {
        let count = |p: &Bits| self.packets.iter().filter(|q| *q == p).count();
        self.packets
            .iter()
            .rev()
            .map(|p| (*p, count(p)))
            .max_by_key(|(_, n)| *n)
    }
}

pub struct BurstDecoder {
    /// Length of the pulse before the gap being received.
    pulse_us: u32,
    /// The packet being received, as read with each coding.
    packets: Vec<Packet>,
    burst: Burst,
    since_packet_us: u32,
}

struct Packet {
    bits: Bits,
    /// Whether the start was received, for a coding that marks it.
    started: bool,
}

impl Packet {
    fn new(coding: Coding) -> Self {
        Self {
            bits: Bits {
                coding,
                ..Bits::default()
            },
            started: coding != Coding::Pulses,
        }
    }
}

impl BurstDecoder {
    /// For bits in the gaps, after `Deglitch::slow`.
    pub fn gaps() -> Self {
        Self::new(&[Coding::ShortGaps, Coding::LongGaps])
    }

    /// For bits in the pulses, after `Deglitch::fast`.
    pub fn pulses() -> Self {
        Self::new(&[Coding::Pulses])
    }

    fn new(codings: &[Coding]) -> Self {
        Self {
            pulse_us: 0,
            packets: codings.iter().map(|c| Packet::new(*c)).collect(),
            burst: Burst::default(),
            since_packet_us: 0,
        }
    }

    /// True while a packet is plausibly being received.
    pub fn receiving(&self) -> bool {
        self.packets.iter().any(|p| p.bits.len >= 4)
    }

    /// True while nothing received so far can become a burst. What was measured before then belongs to something else.
    pub fn idle(&self) -> bool {
        self.burst.packets.is_empty() && !self.receiving()
    }

    /// Returns a burst once nothing has followed its last packet for a while.
    pub fn push(&mut self, span: Span) -> Option<Burst> {
        self.since_packet_us = self.since_packet_us.saturating_add(span.us);
        if span.high {
            self.pulse_us = span.us;
        } else {
            let pulse_us = std::mem::take(&mut self.pulse_us);
            for i in 0..self.packets.len() {
                let symbol = self.packets[i].bits.coding.symbol(pulse_us, span.us);
                if let Symbol::Bit(bit) | Symbol::LastBit(bit) = symbol
                    && self.packets[i].started
                {
                    self.packets[i].bits.push(bit);
                }
                // Anything but a bit is a sync gap, the silence after the last repeat, or an error.
                if !matches!(symbol, Symbol::Bit(_)) || self.packets[i].bits.len == MAX_BITS {
                    self.end_packet(i);
                }
                if symbol == Symbol::Start {
                    self.packets[i].started = true;
                }
            }
        }
        if self.since_packet_us > BURST_END_US {
            self.take()
        } else {
            None
        }
    }

    /// Call when the receiver output has been quiet for a while.
    pub fn flush(&mut self) -> Option<Burst> {
        self.end_packets();
        self.take()
    }

    fn end_packets(&mut self) {
        for i in 0..self.packets.len() {
            self.end_packet(i);
        }
    }

    fn end_packet(&mut self, i: usize) {
        let bits = self.packets[i].bits;
        self.packets[i] = Packet::new(bits.coding);
        if bits.plausible() {
            self.burst.packets.push(bits.without_separator());
            self.since_packet_us = 0;
        }
    }

    fn take(&mut self) -> Option<Burst> {
        let burst = std::mem::take(&mut self.burst);
        (!burst.packets.is_empty()).then_some(burst)
    }
}

/// Collects a run of plausible pulses for display, whatever they encode.
#[derive(Default)]
pub struct RawBurst {
    spans: Vec<Span>,
}

impl RawBurst {
    const MIN_SPANS: usize = 24;
    const MAX_SPANS: usize = 1024;

    /// Returns a finished run of alternating spans, starting with a pulse.
    pub fn push(&mut self, span: Span) -> Option<Vec<Span>> {
        let plausible = if span.high {
            (200..=5000).contains(&span.us)
        } else {
            !self.spans.is_empty() && (200..=12_000).contains(&span.us)
        };
        if plausible && self.spans.len() < Self::MAX_SPANS {
            self.spans.push(span);
            return None;
        }
        self.flush()
    }

    pub fn flush(&mut self) -> Option<Vec<Span>> {
        let spans = std::mem::take(&mut self.spans);
        (spans.len() >= Self::MIN_SPANS).then_some(spans)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    Length(u32),
    Repeats(usize),
    Constant(u8),
    Humidity(u8),
    Temperature(i16),
    Checksum,
    Type(u8),
    /// Sent by a Bresser along with its own packet.
    Twin,
}

impl fmt::Display for Reject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Length(n) => write!(f, "no known sensor sends {n} bits this way"),
            Self::Repeats(n) => write!(f, "only {n} matching repeats"),
            Self::Constant(c) => write!(f, "constant is {c:04b} instead of 1111"),
            Self::Humidity(h) => write!(f, "humidity {h} % is over 100 %"),
            Self::Temperature(t) => write!(f, "temperature {:.1} C is out of range", f32::from(*t) / 10.0),
            Self::Checksum => write!(f, "wrong checksum"),
            Self::Twin => write!(f, "the same sensor sends this in another form too"),
            Self::Type(t) => write!(f, "type is {t} instead of 5 or 9"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    pub model: Model,
    pub id: u16,
    pub battery_ok: bool,
    pub button: bool,
    /// As marked on the switch: 1 is sent as 0.
    pub channel: u8,
    /// Tenths of a degree Celsius.
    pub temp_x10: i16,
    /// None: the sensor does not measure it. Some send a wrong one: see `SensorId::humidity_unverified`.
    pub humidity: Option<u8>,
    /// Bit 37, if sent.
    pub trailing: Option<bool>,
}

impl Reading {
    pub fn parse(bits: Bits) -> Result<Self, Reject> {
        match bits.coding {
            Coding::ShortGaps => Self::parse_auriol(bits),
            Coding::LongGaps => Self::parse_prologue(bits),
            Coding::Pulses => Self::parse_gtwt03(bits),
            Coding::Fsk => Self::parse_emax(bits),
        }
    }

    /// id:8 batt:1 button:1 channel:2 temp:12 const:4, then humidity:8 and one more bit (Auriol), crc:8 (Rubicson) or
    /// humidity:8 (Nexus)
    fn parse_auriol(bits: Bits) -> Result<Self, Reject> {
        let (model, value, trailing) = match bits.len {
            RUBICSON_BITS if bits.value as u8 != rubicson_crc((bits.value >> 8) as u32) => {
                (Model::Nexus, bits.value, None)
            }
            RUBICSON_BITS => (Model::Rubicson, bits.value, None),
            AURIOL_BITS => (Model::Auriol, bits.value >> 1, Some(bits.value & 1 == 1)),
            other => return Err(Reject::Length(other)),
        };
        let field = |shift: u32, width: u32| (value >> shift & ((1 << width) - 1)) as u16;
        let constant = field(8, 4) as u8;
        if constant != 0b1111 {
            return Err(Reject::Constant(constant));
        }
        let last = field(0, 8) as u8;
        let humidity = if model == Model::Rubicson {
            None
        } else if model == Model::Nexus && last == 0 {
            // It does not measure humidity.
            None
        } else if model == Model::Nexus && last > 100 {
            // More likely a damaged Rubicson.
            return Err(Reject::Checksum);
        } else if last > 100 {
            return Err(Reject::Humidity(last));
        } else {
            Some(last)
        };
        Ok(Self {
            model,
            id: field(28, 8),
            battery_ok: field(27, 1) == 1,
            button: field(26, 1) == 1,
            channel: field(24, 2) as u8 + 1,
            // Move the sign bit to bit 15, then shift back arithmetically.
            temp_x10: (field(12, 12) << 4) as i16 >> 4,
            humidity,
            trailing,
        })
    }

    /// type:4 id:8 low:1 button:1 channel:2 temp:12 humidity:8, then possibly one more bit
    fn parse_prologue(bits: Bits) -> Result<Self, Reject> {
        const NO_HUMIDITY: u8 = 0xCC;
        let (value, trailing) = match bits.len {
            PROLOGUE_BITS => (bits.value, None),
            37 => (bits.value >> 1, Some(bits.value & 1 == 1)),
            other => return Err(Reject::Length(other)),
        };
        let field = |shift: u32, width: u32| (value >> shift & ((1 << width) - 1)) as u16;
        let kind = field(32, 4) as u8;
        if !matches!(kind, 5 | 9) {
            return Err(Reject::Type(kind));
        }
        let humidity = match field(0, 8) as u8 {
            NO_HUMIDITY => None,
            h if h > 100 => return Err(Reject::Humidity(h)),
            h => Some(h),
        };
        Ok(Self {
            model: Model::Prologue,
            id: field(24, 8),
            // As measured on a Biltema 84-0820. The description in rtl_433 has it the other way round.
            battery_ok: field(23, 1) == 0,
            button: field(22, 1) == 1,
            channel: field(20, 2) as u8 + 1,
            temp_x10: (field(8, 12) << 4) as i16 >> 4,
            humidity,
            trailing,
        })
    }

    /// id:8 humidity:8 low:1 button:1 channel:2 temp:12 check:8 and one more bit
    fn parse_gtwt03(bits: Bits) -> Result<Self, Reject> {
        /// Sent when the display shows HH.
        const HUMIDITY_HIGH: u8 = 110;
        if bits.len != GTWT03_BITS {
            return Err(Reject::Length(bits.len));
        }
        let field = |shift: u32, width: u32| (bits.value >> shift & ((1 << width) - 1)) as u16;
        if field(1, 8) as u8 != gtwt03_check((bits.value >> 9) as u32) {
            return Self::parse_bresser(bits);
        }
        // The check byte of a Bresser fits by chance once in 256 times.
        let or_bresser = |reject| Self::parse_bresser(bits).map_err(|_| reject);
        let humidity = match field(25, 8) as u8 {
            HUMIDITY_HIGH => 100,
            h if h > 100 => return or_bresser(Reject::Humidity(h)),
            h => h,
        };
        // It sends -50.1 and 70.1 for what it cannot measure.
        let temp_x10 = (field(9, 12) << 4) as i16 >> 4;
        if !(-500..=700).contains(&temp_x10) {
            return or_bresser(Reject::Temperature(temp_x10));
        }
        Ok(Self {
            model: Model::GtWt03,
            id: field(33, 8),
            battery_ok: field(24, 1) == 0,
            button: field(23, 1) == 1,
            channel: field(21, 2) as u8 + 1,
            temp_x10,
            humidity: Some(humidity),
            trailing: None,
        })
    }

    /// id:8 low:1 button:1 channel:2 temp:12 humidity:8 check:8 and one more bit
    ///
    /// The humidity is right from a Clas Ohlson 36-6726, and wrong from a 36-6720, which does not claim to measure it. Nothing
    /// in the packet tells which one it is.
    fn parse_bresser(bits: Bits) -> Result<Self, Reject> {
        if bits.len != BRESSER_BITS {
            return Err(Reject::Length(bits.len));
        }
        let field = |shift: u32, width: u32| (bits.value >> shift & ((1 << width) - 1)) as u16;
        let sum = (1..=4).fold(0u8, |sum, byte| sum.wrapping_add(field(1 + 8 * byte, 8) as u8));
        let channel = field(29, 2) as u8;
        // A packet of zeros has a right check byte. It has no channel, though.
        if field(1, 8) as u8 != sum || channel == 0 {
            return Err(Reject::Checksum);
        }
        // Tenths of a degree Fahrenheit, plus 900. Rounded to tenths of a degree Celsius.
        let temp_x10 = ((f32::from(field(17, 12)) - 900.0 - 320.0) / 1.8).round() as i16;
        if !(-500..=700).contains(&temp_x10) {
            return Err(Reject::Temperature(temp_x10));
        }
        let humidity = field(9, 8) as u8;
        Ok(Self {
            model: Model::Bresser,
            id: field(33, 8),
            battery_ok: field(32, 1) == 0,
            button: field(31, 1) == 1,
            channel,
            temp_x10,
            humidity: (humidity <= 100).then_some(humidity),
            trailing: None,
        })
    }

    /// const:12 channel:4 id:12 low:1 button:1 type:2 const:4 temp:8 const:8 temp:4 humidity:8 check:8, where const is 1010
    /// repeated
    fn parse_emax(bits: Bits) -> Result<Self, Reject> {
        if bits.len != EMAX_BITS {
            return Err(Reject::Length(bits.len));
        }
        let field = |shift: u32, width: u32| (bits.value >> shift & ((1 << width) - 1)) as u16;
        if field(0, 8) as u8 != emax_check((bits.value >> 8) as u64) {
            return Err(Reject::Checksum);
        }
        let humidity = field(8, 8) as u8;
        if humidity > 100 {
            return Err(Reject::Humidity(humidity));
        }
        // 0 is -50 degrees.
        let temp_x10 = (field(28, 8) << 4 | field(16, 4)) as i16 - 500;
        if temp_x10 > 700 {
            return Err(Reject::Temperature(temp_x10));
        }
        Ok(Self {
            model: Model::Emax,
            id: field(44, 12),
            battery_ok: field(43, 1) == 0,
            button: field(42, 1) == 1,
            channel: field(56, 4) as u8,
            temp_x10,
            humidity: Some(humidity),
            trailing: None,
        })
    }

    /// The same packet read as one of a Nexus, whose humidity is by chance the check byte of a Rubicson. That happens to one
    /// in 256.
    pub fn as_nexus(self, bits: Bits) -> Option<Self> {
        let last = bits.value as u8;
        (self.model == Model::Rubicson && last <= 100).then_some(Self {
            model: Model::Nexus,
            humidity: (last > 0).then_some(last),
            ..self
        })
    }

    /// The same packet read as one of a Bresser, whose check byte is by chance that of a GT-WT-03 too.
    pub fn as_bresser(self, bits: Bits) -> Option<Self> {
        (self.model == Model::GtWt03)
            .then(|| Self::parse_bresser(bits).ok())
            .flatten()
    }

    /// What a Bresser sends a second before its own packet: the same reading as a Nexus, usually with 16 zeros after it.
    pub fn bresser_twin(bits: Bits) -> Option<Self> {
        let value = match bits.len {
            NEXUS_BITS => bits.value,
            TWIN_BITS if bits.value & 0xFFFF == 0 => bits.value >> 16,
            _ => return None,
        };
        let field = |shift: u32, width: u32| (value >> shift & ((1 << width) - 1)) as u16;
        (bits.coding == Coding::ShortGaps && field(8, 4) == 0xF).then_some(Self {
            model: Model::Bresser,
            id: field(28, 8),
            battery_ok: field(27, 1) == 1,
            button: field(26, 1) == 1,
            channel: field(24, 2) as u8 + 1,
            temp_x10: (field(12, 12) << 4) as i16 >> 4,
            humidity: None,
            trailing: None,
        })
    }

    /// Parses a packet seen `repeats` times in one burst.
    pub fn accept(bits: Bits, repeats: usize) -> Result<Self, Reject> {
        let reading = Self::parse(bits)?;
        // An FSK packet has enough constant bits to be sure of one copy, and the first of three is always missed.
        if repeats < MIN_REPEATS && bits.coding != Coding::Fsk {
            return Err(Reject::Repeats(repeats));
        }
        Ok(reading)
    }
}

/// CRC-8 with polynomial 0x31 and start value 0x6C, over the 28 bits before it and four zero bits.
pub(crate) fn rubicson_crc(data: u32) -> u8 {
    (data << 4).to_be_bytes().iter().fold(0x6C, |crc, byte| {
        (0..8).fold(
            crc ^ byte,
            |crc, _| if crc & 0x80 == 0 { crc << 1 } else { crc << 1 ^ 0x31 },
        )
    })
}

/// Each bit that is 1 adds (XOR) the value for its place in the byte, whichever byte it is in.
pub(crate) fn gtwt03_check(data: u32) -> u8 {
    const PLACES: [u8; 8] = [0x62, 0xC4, 0x88, 0x10, 0x20, 0x40, 0x80, 0x00];
    (0..32)
        .filter(|bit| data >> bit & 1 == 1)
        .fold(0x2D, |sum, bit| sum ^ PLACES[bit % 8])
}

impl fmt::Display for Reading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} ch {} temp {:.1} C",
            self.sensor(),
            self.channel,
            f32::from(self.temp_x10) / 10.0,
        )?;
        if let Some(humidity) = self.humidity {
            let doubt = if self.sensor().humidity_unverified() {
                " (unverified)"
            } else {
                ""
            };
            write!(f, " humidity {humidity} %{doubt}")?;
        }
        write!(
            f,
            " battery {} button {}",
            if self.battery_ok { "OK" } else { "LOW" },
            u8::from(self.button),
        )?;
        match self.trailing {
            Some(bit) => write!(f, " trailing {}", u8::from(bit)),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const VECTOR: Bits = Bits {
        value: 0xB51FC7EAE,
        len: 37,
        coding: Coding::ShortGaps,
    };

    /// Received from the sensor while its display fell from 24.4 C towards 24 C at 33 %.
    const CAPTURED: Bits = Bits {
        value: 0x11701E3E42,
        len: 37,
        coding: Coding::ShortGaps,
    };

    /// Received from a Biltema 84-0820.
    const PROLOGUE: Bits = Bits {
        value: 0x132C021845,
        len: 37,
        coding: Coding::LongGaps,
    };

    fn short(value: u128, len: u32) -> Bits {
        Bits {
            value,
            len,
            coding: Coding::ShortGaps,
        }
    }

    fn long(value: u128) -> Bits {
        Bits { value, ..PROLOGUE }
    }

    fn span(high: bool, us: u32) -> Span {
        Span { high, us }
    }

    /// Received from a Biltema 84-0807 on channel 3. Its display showed 26.6 C and 40 %.
    const GTWT03: Bits = Bits {
        value: 0x59_2821_0A59 << 1,
        len: 41,
        coding: Coding::Pulses,
    };

    fn transmit(bits: Bits, repeats: usize) -> Vec<Span> {
        let [zero, one, end] = match bits.coding {
            Coding::ShortGaps => [1000, 2000, 4000],
            Coding::LongGaps => [1910, 3840, 8650],
            Coding::Pulses | Coding::Fsk => return transmit_pulses(bits, repeats),
        };
        let mut out = Vec::new();
        for _ in 0..repeats {
            for i in (0..bits.len).rev() {
                out.push(span(true, 500));
                out.push(span(false, if bits.value >> i & 1 == 1 { one } else { zero }));
            }
            out.push(span(true, 500));
            out.push(span(false, end));
        }
        out
    }

    /// The next packet follows at once.
    fn transmit_pulses(bits: Bits, repeats: usize) -> Vec<Span> {
        let mut out = Vec::new();
        for _ in 0..repeats {
            out.extend([span(true, 870), span(false, 840)].repeat(4));
            for i in (0..bits.len).rev() {
                let [pulse, gap] = if bits.value >> i & 1 == 1 {
                    [530, 320]
                } else {
                    [255, 600]
                };
                out.extend([span(true, pulse), span(false, gap)]);
            }
        }
        out
    }

    /// What either chain makes of it.
    fn decode(spans: &[Span]) -> Vec<Burst> {
        let mut bursts = decode_with(Deglitch::slow(), BurstDecoder::gaps(), spans);
        bursts.extend(decode_with(Deglitch::fast(), BurstDecoder::pulses(), spans));
        bursts
    }

    fn decode_with(mut deglitch: Deglitch, mut decoder: BurstDecoder, spans: &[Span]) -> Vec<Burst> {
        let mut bursts: Vec<_> = spans
            .iter()
            .filter_map(|s| deglitch.push(*s))
            .collect::<Vec<_>>()
            .into_iter()
            .filter_map(|s| decoder.push(s))
            .collect();
        bursts.extend(deglitch.flush().and_then(|s| decoder.push(s)));
        bursts.extend(decoder.flush());
        bursts
    }

    /// Repeatable noise: spans of 1..=max us.
    fn noise(count: usize, max: u32) -> Vec<Span> {
        let mut x = 0x2545_F491_u32;
        (0..count)
            .map(|i| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                span(i % 2 == 0, x % max + 1)
            })
            .collect()
    }

    #[test]
    fn parses_the_vector() {
        let r = Reading::parse(VECTOR).unwrap();
        assert_eq!((r.id, r.channel, r.temp_x10, r.humidity), (0x5A, 1, -29, Some(87)));
        assert!(r.battery_ok && !r.button);
        assert_eq!(
            r.to_string(),
            "auriol-5A ch 1 temp -2.9 C humidity 87 % battery OK button 0 trailing 0"
        );
    }

    #[test]
    fn accepts_the_captured_packet() {
        let (bits, n) = decode(&transmit(CAPTURED, 11))[0].best().unwrap();
        assert_eq!((bits, n), (CAPTURED, 11));
        assert_eq!(
            Reading::accept(bits, n).unwrap().to_string(),
            "auriol-8B ch 1 temp 24.1 C humidity 33 % battery OK button 0 trailing 0"
        );
    }

    /// Received after moving the switch, and checked against the display.
    #[test]
    fn parses_captures_from_the_other_channels() {
        let parse = |value| {
            let r = Reading::parse(short(value, 37)).unwrap();
            (r.id, r.channel, r.temp_x10, r.humidity)
        };
        assert_eq!(parse(0x11721E3E42), (0x8B, 2, 241, Some(33)));
        assert_eq!(parse(0x1174207E46), (0x8B, 3, 259, Some(35)));
    }

    /// Two consecutive transmissions from a freezer.
    #[test]
    fn parses_captures_around_zero() {
        let temp = |value| Reading::parse(short(value, 37)).unwrap().temp_x10;
        assert_eq!(temp(0x1170003E46), 1);
        assert_eq!(temp(0x1171FEBE46), -11);
    }

    #[test]
    fn decodes_ten_repeats_from_spans() {
        let bursts = decode(&transmit(VECTOR, 10));
        assert_eq!(bursts.len(), 1);
        assert_eq!(bursts[0].best(), Some((VECTOR, 10)));
    }

    #[test]
    fn finds_the_burst_between_noise() {
        let mut spans = noise(5000, 100);
        spans.extend(transmit(VECTOR, 10));
        spans.extend(noise(5000, 100));
        let bursts = decode(&spans);
        assert_eq!(bursts.len(), 1);
        let (bits, n) = bursts[0].best().unwrap();
        assert_eq!(bits, VECTOR);
        assert!(n >= 8, "{n}");
    }

    #[test]
    fn glitches_do_not_split_spans() {
        let mut spans = Vec::new();
        for s in transmit(VECTOR, 3) {
            let half = s.us / 2;
            spans.extend([span(s.high, half), span(!s.high, 30), span(s.high, s.us - half - 30)]);
        }
        assert_eq!(decode(&spans)[0].best(), Some((VECTOR, 3)));
    }

    /// As received from a weak sensor: false pulses in every gap, and dropouts in the pulses.
    #[test]
    fn false_pulses_in_the_gaps_do_not_split_packets() {
        let mut spans = Vec::new();
        for s in transmit(CAPTURED, 11) {
            if s.high {
                spans.extend([span(true, 200), span(false, 80), span(true, 260)]);
            } else {
                spans.extend([
                    span(false, s.us - 700),
                    span(true, 160),
                    span(false, 290),
                    span(true, 53),
                    span(false, 197),
                ]);
            }
        }
        assert_eq!(decode(&spans)[0].best(), Some((CAPTURED, 11)));
    }

    #[test]
    fn clean_pulses_keep_their_length() {
        let mut deglitch = Deglitch::slow();
        let spans: Vec<_> = transmit(VECTOR, 2).iter().filter_map(|s| deglitch.push(*s)).collect();
        assert!(spans.len() > 140);
        for (got, sent) in spans[1..].iter().zip(transmit(VECTOR, 2)) {
            assert_eq!(got.high, sent.high);
            assert!(got.us.abs_diff(sent.us) <= 100, "{got:?} {sent:?}");
        }
    }

    #[test]
    fn separate_transmissions_are_separate_bursts() {
        let mut spans = transmit(VECTOR, 4);
        spans.extend([span(true, 500), span(false, 5_000_000)]);
        spans.extend(transmit(VECTOR, 5));
        let counts: Vec<_> = decode(&spans).iter().map(|b| b.packets.len()).collect();
        assert_eq!(counts, [4, 5]);
    }

    #[test]
    fn majority_beats_a_damaged_repeat() {
        let mut spans = transmit(
            Bits {
                value: VECTOR.value ^ 1 << 9,
                ..VECTOR
            },
            1,
        );
        spans.extend(transmit(VECTOR, 3));
        assert_eq!(decode(&spans)[0].best(), Some((VECTOR, 3)));
    }

    #[test]
    fn keeps_packets_of_other_lengths() {
        let odd = short(0xABC_DEF0_1234, 44);
        let (bits, n) = decode(&transmit(odd, 6))[0].best().unwrap();
        assert_eq!((bits, n), (odd, 6));
        assert_eq!(Reading::accept(bits, n), Err(Reject::Length(44)));
    }

    #[test]
    fn rejects_what_the_rules_forbid() {
        let with = |value: u128| short(value << 1, 37);
        assert_eq!(Reading::accept(VECTOR, 2), Err(Reject::Repeats(2)));
        assert!(Reading::accept(VECTOR, 3).is_ok());
        assert_eq!(Reading::parse(with(0x5A8FE3E57)), Err(Reject::Constant(0b1110)));
        assert!(Reading::parse(with(0x5A8FE3F64)).is_ok());
        assert_eq!(Reading::parse(with(0x5A8FE3F65)), Err(Reject::Humidity(101)));
    }

    /// Received from a Suomen Lämpömittari 7351. Its display showed 24.7, 25.7 and 25.9 C for the first three.
    #[test]
    fn accepts_captures_from_a_rubicson() {
        for (value, temp_x10) in [
            (0xFB80F7FBA, 247),
            (0xFB8101FBE, 257),
            (0xFB8103F67, 259),
            (0xFB8104FC9, 260),
        ] {
            let sent = short(value, 36);
            let (bits, n) = decode(&transmit(sent, 12))[0].best().unwrap();
            assert_eq!((bits, n), (sent, 12));
            let r = Reading::accept(bits, n).unwrap();
            assert_eq!(
                (r.model, r.id, r.channel, r.temp_x10, r.humidity, r.battery_ok),
                (Model::Rubicson, 0xFB, 1, temp_x10, None, true)
            );
        }
        let r = Reading::parse(short(0xFB8101FBE, 36));
        assert_eq!(
            r.unwrap().to_string(),
            "rubicson-FB ch 1 temp 25.7 C battery OK button 0"
        );
    }

    /// The sensor of an MTX 86-01355 sends one more gap between only 6 copies: 1.52 ms with new batteries, 1.83 ms with weak
    /// ones. The check byte of the last one would be a possible humidity.
    #[test]
    fn accepts_captures_from_a_rubicson_with_a_separator() {
        for (value, text) in [
            (0x0A8100F88, "rubicson-0A ch 1 temp 25.6 C battery OK button 0"),
            (0x0A8103FA5, "rubicson-0A ch 1 temp 25.9 C battery OK button 0"),
            (0xE10143F18, "rubicson-E1 ch 1 temp 32.3 C battery LOW button 0"),
        ] {
            let sent = short(value, 36);
            for separators in [[1520, 1520], [1640, 1700], [1830, 1830]] {
                let mut spans = Vec::new();
                for i in 0..6 {
                    spans.extend(&transmit(sent, 1)[..72]);
                    let separator = span(false, separators[i % 2]);
                    spans.extend([span(true, 510), separator, span(true, 545), span(false, 3890)]);
                }
                let bursts = decode(&spans);
                assert_eq!(bursts.len(), 1);
                assert_eq!(bursts[0].packets, [sent; 6]);
                assert_eq!(Reading::accept(sent, 6).unwrap().to_string(), text);
            }
        }
    }

    #[test]
    fn accepts_captures_from_a_nexus() {
        // The display showed 25.1 C and 29 % for the last one.
        for (value, temp_x10, humidity) in [(0x2C80F4F21, 244, 33), (0x2C80F9F1E, 249, 30), (0x2C80FBF1D, 251, 29)] {
            let r = Reading::accept(short(value, 36), 8).unwrap();
            assert_eq!(r.sensor().to_string(), "nexus-1-2C");
            assert_eq!((r.temp_x10, r.humidity, r.battery_ok), (temp_x10, Some(humidity), true));
        }
    }

    /// Received from a Clas Ohlson 36-6720 when its display showed 23.6 and 24.5 C.
    #[test]
    fn accepts_captures_from_a_bresser() {
        for (value, temp_x10, humidity) in [
            (0x16A2CD81C8A, 236, 14),
            (0x16A2CE81C9A, 240, 14),
            (0x16A2CFA1CAC, 245, 14),
            (0x16A2D0C1ABC, 250, 13),
        ] {
            let sent = Bits { value, ..GTWT03 };
            assert_eq!(decode(&transmit(sent, 20))[0].best(), Some((sent, 20)));
            let r = Reading::accept(sent, 20).unwrap();
            assert_eq!(r.sensor().to_string(), "bresser-1-B5");
            assert_eq!(
                (r.channel, r.temp_x10, r.humidity, r.button, r.battery_ok),
                (1, temp_x10, Some(humidity), false, true)
            );
            for bit in 1..41 {
                let damaged = Bits {
                    value: value ^ 1 << bit,
                    ..GTWT03
                };
                assert!(Reading::parse(damaged).is_err(), "{bit}");
            }
        }
        // All zeros have the right sum.
        assert!(Reading::parse(Bits { value: 0, ..GTWT03 }).is_err());
    }

    #[test]
    fn a_damaged_rubicson_is_not_an_auriol() {
        for bit in (0..8).chain(12..36) {
            let value = 0xFB8103F67 ^ 1 << bit;
            // It can only pass for a Nexus, which has no check byte. The registry knows better.
            match Reading::parse(short(value, 36)) {
                Ok(r) => assert_eq!(r.model, Model::Nexus, "{bit}"),
                Err(e) => assert_eq!(e, Reject::Checksum, "{bit}"),
            }
        }
    }

    #[test]
    fn accepts_a_captured_prologue() {
        for (value, temp_x10) in [(PROLOGUE.value, 268), (0x132C021C45, 270)] {
            let (bits, n) = decode(&transmit(long(value), 7))[0].best().unwrap();
            assert_eq!((bits, n), (long(value), 7));
            let r = Reading::accept(bits, n).unwrap();
            assert_eq!(
                (r.model, r.id, r.channel, r.temp_x10, r.humidity, r.battery_ok),
                (Model::Prologue, 0x96, 1, temp_x10, Some(34), true)
            );
        }
    }

    #[test]
    fn parses_what_other_prologues_send() {
        // -11.6 C on channel 3 with the button pressed, the battery low and no humidity sensor.
        let r = Reading::parse(Bits {
            value: 0x596E_F8CCC,
            len: 36,
            coding: Coding::LongGaps,
        })
        .unwrap();
        assert_eq!((r.id, r.channel, r.temp_x10, r.humidity), (0x96, 3, -116, None));
        assert!(!r.battery_ok && r.button);
        assert_eq!(Reading::parse(long(PROLOGUE.value ^ 1 << 36)), Err(Reject::Type(1)));
        assert_eq!(
            Reading::parse(long(PROLOGUE.value | 0xFF << 1)),
            Err(Reject::Humidity(255))
        );
    }

    /// The signal strength measured during a false start must not be taken for that of the next burst.
    #[test]
    fn a_false_start_leaves_the_decoder_idle() {
        let mut decoder = BurstDecoder::gaps();
        assert!(decoder.idle());
        // Too few bits for a packet, then the silence after them.
        for s in transmit(short(0b10110, 5), 1) {
            assert!(decoder.push(s).is_none());
        }
        assert!(decoder.idle());

        // A packet is not idle until its burst has been taken.
        let sent = transmit(CAPTURED, 1);
        for s in &sent[..20] {
            assert!(decoder.push(*s).is_none());
        }
        assert!(!decoder.idle());
        for s in &sent[20..] {
            assert!(decoder.push(*s).is_none());
        }
        assert!(!decoder.idle());
        assert!(decoder.flush().is_some());
        assert!(decoder.idle());
    }

    /// Received from two Clas Ohlson 36-6726 on all channels, some of them after they were breathed on.
    #[test]
    fn accepts_captures_from_a_bresser_with_humidity() {
        for (value, id, temp_x10, humidity) in [
            (0x1C02D303F5A, "bresser-1-E0", 260, 31),
            (0x1C02D1A9BA0, "bresser-1-E0", 254, 77),
            (0x0AE2D42B8D4, "bresser-1-57", 265, 92),
            (0x0AE4D56A0F0, "bresser-2-57", 271, 80),
            (0x0AE6D62B732, "bresser-3-57", 274, 91),
        ] {
            let r = Reading::accept(Bits { value, ..GTWT03 }, 20).unwrap();
            assert_eq!(r.sensor().to_string(), id);
            assert_eq!((r.temp_x10, r.humidity, r.battery_ok), (temp_x10, Some(humidity), true));
            assert_eq!(r.to_string().contains("(unverified)"), r.channel == 1);
        }
    }

    /// Runs of equal bits are where one kind of gaps can be taken for the other.
    #[test]
    fn each_kind_of_gaps_is_read_as_itself_only() {
        for temp in 0..=0xFFF_u128 {
            let auriol = short(0x8B << 29 | 1 << 28 | temp << 13 | 0xF << 9 | 33 << 1, 37);
            let prologue = long(0x9_0000_0000 << 1 | temp << 9 | 1);
            for sent in [auriol, prologue] {
                let bursts = decode(&transmit(sent, 5));
                assert_eq!(bursts.len(), 1);
                assert_eq!(bursts[0].packets, [sent; 5]);
            }
        }
    }

    #[test]
    fn accepts_captures_from_a_gtwt03() {
        for (value, temp_x10, humidity, button) in [
            (0x59_2821_0A59, 266, 40, false),
            (0x59_2861_0AD9, 266, 40, true),
            (0x59_2721_0D49, 269, 39, false),
        ] {
            let sent = Bits {
                value: value << 1,
                ..GTWT03
            };
            let bursts = decode(&transmit(sent, 20));
            assert_eq!(bursts.len(), 1);
            assert_eq!(bursts[0].best(), Some((sent, 20)));
            let r = Reading::accept(sent, 20).unwrap();
            assert_eq!(
                (r.model, r.id, r.channel, r.temp_x10, r.humidity, r.button, r.battery_ok),
                (Model::GtWt03, 0x59, 3, temp_x10, Some(humidity), button, true)
            );
        }
    }

    /// Examples in rtl_433, from another sensor of this kind.
    #[test]
    fn parses_what_other_gtwt03_send() {
        let parse = |inverted: u128| {
            let r = Reading::parse(Bits {
                value: (inverted ^ 0xFF_FFFF_FFFF) << 1,
                ..GTWT03
            })
            .unwrap();
            (r.channel, r.temp_x10, r.humidity, r.battery_ok, r.button)
        };
        assert_eq!(parse(0x17_CFBE_FA6A), (1, 261, Some(48), true, true));
        assert_eq!(parse(0x01_CF6F_11B2), (2, 238, Some(48), false, false));
        assert_eq!(parse(0x01_C8D0_2B76), (3, -44, Some(55), true, false));
    }

    #[test]
    fn rejects_a_damaged_gtwt03() {
        for bit in 1..41 {
            let damaged = Bits {
                value: GTWT03.value ^ 1 << bit,
                ..GTWT03
            };
            // The highest bit of a byte does not count in the check.
            if matches!(bit, 16 | 24 | 32 | 40) {
                continue;
            }
            assert_eq!(Reading::parse(damaged), Err(Reject::Checksum), "{bit}");
        }
    }

    /// Weak signals make pulses shorter and gaps longer, strong ones the other way round, and noise adds false edges.
    #[test]
    fn decodes_uneven_gtwt03_pulses() {
        for change in [-90, -50, 50, 90] {
            let spans: Vec<_> = transmit(GTWT03, 6)
                .into_iter()
                .flat_map(|s| {
                    let us = s.us.saturating_add_signed(if s.high { change } else { -change });
                    [span(s.high, us / 2), span(!s.high, 30), span(s.high, us - us / 2 - 30)]
                })
                .collect();
            let (bits, n) = decode(&spans)[0].best().unwrap();
            assert_eq!(bits, GTWT03, "{change}");
            assert!(n >= 5, "{change}: {n}");
        }
    }

    #[test]
    fn raw_burst_keeps_the_pulse_train_only() {
        let mut raw = RawBurst::default();
        let mut spans = noise(100, 150);
        let sent = transmit(VECTOR, 2);
        spans.extend(&sent);
        spans.push(span(true, 50));
        let runs: Vec<_> = spans.into_iter().filter_map(|s| raw.push(s)).collect();
        assert_eq!(runs, [sent]);
    }
}
