//! OOK pulse-distance decoder. No hardware dependencies.
//!
//! edges -> `Span`s -> `Deglitch` -> `BurstDecoder` -> `Burst` -> `Reading`

use std::fmt;

use crate::sensor::Model;

/// The length tells these two apart: only by chance would the check byte of one be a wrong humidity of the other.
pub const RUBICSON_BITS: u32 = 36;
/// The meaning of the last bit is unknown.
pub const AURIOL_BITS: u32 = 37;
/// Without the bit that may follow. The long gaps tell it from the others.
pub const PROLOGUE_BITS: u32 = 36;
pub const MIN_REPEATS: usize = 3;

const MAX_BITS: u32 = 128;
const PULSE_US: std::ops::RangeInclusive<u32> = 250..=900;
/// Longer than any 36-bit packet, so a repeat still being received cannot end the burst.
const BURST_END_US: u32 = 200_000;

/// Time the receiver output stayed at one level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub high: bool,
    pub us: u32,
}

/// Removes short false pulses and dropouts: a sliding average over the last 400 us with hysteresis.
///
/// A weak signal has false pulses of up to some 160 us in its gaps. It takes a high level for 70 % of the window to start a
/// pulse and a low one for half of it to end the pulse, so pulses come out some 80 us short and gaps that much longer.
#[derive(Default)]
pub struct Deglitch {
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
    const SAMPLES: u32 = 20;
    const FULL: u32 = (1 << Self::SAMPLES) - 1;
    const RISE: u32 = Self::SAMPLES * 7 / 10;
    const FALL: u32 = Self::SAMPLES / 2;

    /// Returns the span that ended, if any. One level cannot change the output more than once.
    pub fn push(&mut self, span: Span) -> Option<Span> {
        let time = self.rest_us.saturating_add(span.us);
        self.rest_us = time % Self::SAMPLE_US;
        let samples = time / Self::SAMPLE_US;
        self.us = self.us.saturating_add(samples * Self::SAMPLE_US);
        let mut ended = None;
        // Once the window is full of one level, more of it changes nothing.
        for n in 1..=samples.min(Self::SAMPLES) {
            self.window = (self.window << 1 | u32::from(span.high)) & Self::FULL;
            let highs = self.window.count_ones();
            let high = if self.high {
                highs > Self::FALL
            } else {
                highs >= Self::RISE
            };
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
        let last = std::mem::take(self);
        (last.us > 0).then_some(Span {
            high: last.high,
            us: last.us,
        })
    }
}

/// The gaps that a sensor sends its bits with. Those of one kind are twice as long as those of the other, so a gap of 2 ms
/// can be a 1 or a 0. Both are tried on everything received.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Gaps {
    /// 1 ms is 0, 2 ms is 1 and 4 ms ends the packet.
    #[default]
    Short,
    /// 2 ms is 0, 4 ms is 1 and 9 ms ends the packet.
    Long,
}

impl Gaps {
    /// None: the gap ends the packet, whether it should or not.
    fn bit(self, us: u32) -> Option<bool> {
        match (self, us) {
            (Self::Short, 600..=1450) | (Self::Long, 1500..=2700) => Some(false),
            (Self::Short, 1500..=2800) | (Self::Long, 3200..=4700) => Some(true),
            _ => None,
        }
    }
}

/// Bits in the order received, the last one in bit 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Bits {
    pub value: u128,
    pub len: u32,
    pub gaps: Gaps,
}

impl Bits {
    fn push(&mut self, bit: bool) {
        self.value = self.value << 1 | u128::from(bit);
        self.len += 1;
    }

    /// Whether this is worth keeping, and not noise or a piece of a packet with the other kind of gaps.
    fn plausible(&self) -> bool {
        match self.gaps {
            // Zeros with long gaps look like ones, and a temperature of 0 has many.
            Gaps::Short => self.len >= 12 && self.value.count_ones() < self.len,
            // Ones with short gaps look like zeros. There are never this many in a row.
            Gaps::Long => self.len >= 24,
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
    pulse_ok: bool,
    /// The packet being received, as read with either kind of gaps.
    packets: [Bits; 2],
    burst: Burst,
    since_packet_us: u32,
}

impl Default for BurstDecoder {
    fn default() -> Self {
        Self {
            pulse_ok: false,
            packets: [Gaps::Short, Gaps::Long].map(|gaps| Bits {
                gaps,
                ..Bits::default()
            }),
            burst: Burst::default(),
            since_packet_us: 0,
        }
    }
}

impl BurstDecoder {
    /// True while a packet is plausibly being received.
    pub fn receiving(&self) -> bool {
        self.packets.iter().any(|p| p.len >= 4)
    }

    /// Returns a burst once nothing has followed its last packet for a while.
    pub fn push(&mut self, span: Span) -> Option<Burst> {
        self.since_packet_us = self.since_packet_us.saturating_add(span.us);
        if span.high {
            self.pulse_ok = PULSE_US.contains(&span.us);
            if !self.pulse_ok {
                self.end_packets();
            }
        } else {
            let pulse_ok = std::mem::take(&mut self.pulse_ok);
            for i in 0..self.packets.len() {
                match self.packets[i].gaps.bit(span.us).filter(|_| pulse_ok) {
                    Some(bit) => self.packets[i].push(bit),
                    // A sync gap, the silence after the last repeat, or an error.
                    None => self.end_packet(i),
                }
                if self.packets[i].len == MAX_BITS {
                    self.end_packet(i);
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
        let bits = self.packets[i];
        self.packets[i] = Bits {
            gaps: bits.gaps,
            ..Bits::default()
        };
        if bits.plausible() {
            self.burst.packets.push(bits);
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
    Checksum,
    Type(u8),
}

impl fmt::Display for Reject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Length(n) => write!(f, "{n} bits instead of {RUBICSON_BITS} or {AURIOL_BITS}"),
            Self::Repeats(n) => write!(f, "only {n} matching repeats"),
            Self::Constant(c) => write!(f, "constant is {c:04b} instead of 1111"),
            Self::Humidity(h) => write!(f, "humidity {h} % is over 100 %"),
            Self::Checksum => write!(f, "wrong checksum"),
            Self::Type(t) => write!(f, "type is {t} instead of 5 or 9"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    pub model: Model,
    pub id: u8,
    pub battery_ok: bool,
    pub button: bool,
    /// As marked on the switch: 1 is sent as 0.
    pub channel: u8,
    /// Tenths of a degree Celsius.
    pub temp_x10: i16,
    /// None: the sensor does not measure it.
    pub humidity: Option<u8>,
    /// Bit 37, if sent.
    pub trailing: Option<bool>,
}

impl Reading {
    /// id:8 batt:1 button:1 channel:2 temp:12 const:4, then humidity:8 and one more bit (Auriol) or crc:8 (Rubicson)
    pub fn parse(bits: Bits) -> Result<Self, Reject> {
        if bits.gaps == Gaps::Long {
            return Self::parse_prologue(bits);
        }
        let (model, value, trailing) = match bits.len {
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
            if last != rubicson_crc((value >> 8) as u32) {
                return Err(Reject::Checksum);
            }
            None
        } else if last > 100 {
            return Err(Reject::Humidity(last));
        } else {
            Some(last)
        };
        Ok(Self {
            model,
            id: field(28, 8) as u8,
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
            id: field(24, 8) as u8,
            // As measured on a Biltema 84-0820. The description in rtl_433 has it the other way round.
            battery_ok: field(23, 1) == 0,
            button: field(22, 1) == 1,
            channel: field(20, 2) as u8 + 1,
            temp_x10: (field(8, 12) << 4) as i16 >> 4,
            humidity,
            trailing,
        })
    }

    /// Parses a packet seen `repeats` times in one burst.
    pub fn accept(bits: Bits, repeats: usize) -> Result<Self, Reject> {
        let reading = Self::parse(bits)?;
        if repeats < MIN_REPEATS {
            return Err(Reject::Repeats(repeats));
        }
        Ok(reading)
    }
}

/// CRC-8 with polynomial 0x31 and start value 0x6C, over the 28 bits before it and four zero bits.
fn rubicson_crc(data: u32) -> u8 {
    (data << 4).to_be_bytes().iter().fold(0x6C, |crc, byte| {
        (0..8).fold(
            crc ^ byte,
            |crc, _| if crc & 0x80 == 0 { crc << 1 } else { crc << 1 ^ 0x31 },
        )
    })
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
            write!(f, " humidity {humidity} %")?;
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
        gaps: Gaps::Short,
    };

    /// Received from the sensor while its display fell from 24.4 C towards 24 C at 33 %.
    const CAPTURED: Bits = Bits {
        value: 0x11701E3E42,
        len: 37,
        gaps: Gaps::Short,
    };

    /// Received from a Biltema 84-0820.
    const PROLOGUE: Bits = Bits {
        value: 0x132C021845,
        len: 37,
        gaps: Gaps::Long,
    };

    fn short(value: u128, len: u32) -> Bits {
        Bits {
            value,
            len,
            gaps: Gaps::Short,
        }
    }

    fn long(value: u128) -> Bits {
        Bits { value, ..PROLOGUE }
    }

    fn span(high: bool, us: u32) -> Span {
        Span { high, us }
    }

    fn transmit(bits: Bits, repeats: usize) -> Vec<Span> {
        let [zero, one, end] = match bits.gaps {
            Gaps::Short => [1000, 2000, 4000],
            Gaps::Long => [1910, 3840, 8650],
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

    fn decode(spans: &[Span]) -> Vec<Burst> {
        let (mut deglitch, mut decoder) = (Deglitch::default(), BurstDecoder::default());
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
        let mut deglitch = Deglitch::default();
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

    #[test]
    fn a_damaged_rubicson_is_not_an_auriol() {
        for bit in (0..8).chain(12..36) {
            let value = 0xFB8103F67 ^ 1 << bit;
            assert_eq!(Reading::parse(short(value, 36)), Err(Reject::Checksum), "{bit}");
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
            gaps: Gaps::Long,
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
