//! Acts as wireless sensors: readings to radio signals, and when to send them. No hardware dependencies.

use serde::{Deserialize, Serialize};

use crate::{
    decoder::{gtwt03_check, rubicson_crc},
    fsk::emax_check,
    sensor::{Measurement, Model, SensorId},
};

/// None sends for more than 2.1 % of the time. The band allows a tenth.
pub const MAX_SENDING: usize = 4;
/// By default, a value older than this is not sent any more, so that a display cannot show it for good. Receivers take a
/// sensor for offline after the same time.
pub const MAX_AGE_MS: i64 = 600_000;
/// Silence after each transmission. Without it receivers take two in a row for one, and lose one of them. This firmware needs
/// more than 300 ms.
pub const PAUSE_MS: u32 = 400;
/// The clock for the time without power is not accurate enough to keep the rhythm any longer.
const MAX_RESTART_MS: i64 = 600_000;
/// Room for a saved schedule. Four of the longest entries fit.
pub const SAVED_LEN: usize = 640;

/// A carrier switched on and off, or between two frequencies, in symbols of equal length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signal {
    pub symbol_us: u32,
    /// Eight symbols in each byte, the first one in the highest bit. 1 is carrier on, or the higher frequency.
    pub symbols: Vec<u8>,
    /// The carrier stays on and changes its frequency.
    pub fsk: bool,
}

impl Signal {
    /// `spans` are numbers of symbols: carrier on, off, on and so on.
    fn new(symbol_us: u32, spans: &[usize]) -> Self {
        let symbols = spans
            .iter()
            .enumerate()
            .flat_map(|(i, span)| std::iter::repeat_n(i % 2 == 0, *span));
        Self::from_symbols(symbol_us, symbols)
    }

    fn from_symbols(symbol_us: u32, all: impl Iterator<Item = bool>) -> Self {
        let mut symbols = Vec::new();
        for (count, on) in all.enumerate() {
            if count % 8 == 0 {
                symbols.push(0);
            }
            if let Some(last) = symbols.last_mut()
                && on
            {
                *last |= 0x80 >> (count % 8);
            }
        }
        Self {
            symbol_us,
            symbols,
            fsk: false,
        }
    }

    /// Exponent and mantissa of the symbol rate, as the CC1101 takes them: (256 + m) * 2^e * 26 MHz / 2^28.
    pub fn rate(&self) -> (u8, u8) {
        let scaled = (1 << 28) / (26 * self.symbol_us);
        let e = scaled.ilog2() - 8;
        let m = ((scaled + (1 << e >> 1)) >> e) - 256;
        (e as u8, m.min(255) as u8)
    }

    pub fn duration_ms(&self) -> u32 {
        self.symbols.len() as u32 * 8 * self.symbol_us / 1000
    }
}

/// The transmission of a sensor with this ID, or why there is none. Lengths and numbers of copies are those of recorded sensors.
pub fn encode(id: SensorId, measured: &Measurement) -> Result<Signal, &'static str> {
    let (model, number) = match id {
        SensorId::Radio(model, number) => (model, number),
        SensorId::Any(..) => return Err("A sensor to send needs an ID of its own, such as rubicson-5A"),
        SensorId::Wired(_) => return Err("A wired sensor cannot be sent as itself. Use an ID such as rubicson-5A"),
    };
    let temp_x10 = tenths(measured.temp_x100);
    if !(-500..=700).contains(&temp_x10) {
        return Err("The temperature must be from -50 to 70 degrees");
    }
    let channel = channel(id, measured);
    if !(1..=3).contains(&channel) {
        return Err("The channel must be 1 to 3");
    }
    let packet = Packet {
        id: u64::from(number & 0xFFF),
        channel: u64::from(channel),
        temp_x10,
        humidity: measured.humidity.map(|h| h.min(100)),
        low: measured.battery_low == Some(true),
    };
    Ok(match model {
        Model::Rubicson => packet.rubicson(),
        Model::Auriol => packet.auriol(),
        Model::Nexus => packet.nexus(),
        Model::Prologue => packet.prologue(),
        Model::GtWt03 => packet.gtwt03(),
        Model::Bresser => packet.bresser(),
        Model::Emax => packet.emax(),
    })
}

/// That of the ID, if it has one. A Rubicson is always on the first.
fn channel(id: SensorId, measured: &Measurement) -> u8 {
    match id {
        SensorId::Radio(Model::Auriol, _) => measured.channel.unwrap_or(1),
        _ => id.channel().unwrap_or(1),
    }
}

/// Whether a sensor with this ID can be sent at all, or why not.
pub fn check_id(id: SensorId) -> Result<(), &'static str> {
    encode(id, &Measurement::default()).map(drop)
}

/// What all of them send in some form. Without a humidity they send what the protocol has for that, or 0.
struct Packet {
    id: u64,
    channel: u64,
    temp_x10: i16,
    humidity: Option<u8>,
    low: bool,
}

/// `len` bits in the gaps after pulses of one symbol. `ends` are the spans after the last bit.
fn gaps(bits: u64, len: u32, [zero, one]: [usize; 2], ends: &[usize]) -> Vec<usize> {
    let mut spans = Vec::with_capacity(2 * len as usize + ends.len());
    for i in (0..len).rev() {
        spans.extend([1, if bits >> i & 1 == 1 { one } else { zero }]);
    }
    spans.extend(ends);
    spans
}

/// 41 bits in the length of the pulses, after four long ones.
fn pulses(bits: u64) -> Vec<usize> {
    let mut spans = [3, 3].repeat(4);
    for i in (0..41).rev() {
        spans.extend(if bits >> i & 1 == 1 { [2, 1] } else { [1, 2] });
    }
    spans
}

impl Packet {
    /// Two's complement in 12 bits.
    fn temp(&self) -> u64 {
        u64::from(self.temp_x10 as u16 & 0xFFF)
    }

    fn humidity_or(&self, none: u8) -> u64 {
        self.humidity.unwrap_or(none).into()
    }

    /// id:8 battery ok:1 button:1 channel:2 temp:12 const:4, which four of them start with
    fn start(&self) -> u64 {
        self.id << 20 | u64::from(!self.low) << 19 | (self.channel - 1) << 16 | self.temp() << 4 | 0xF
    }

    /// As the sensors of the Bright 021295, the Horisont 193002 and the MTX 86-01355. They have a gap more before the one
    /// that ends the packet, both after a pulse.
    fn rubicson(&self) -> Signal {
        let bits = self.start() << 8 | u64::from(rubicson_crc(self.start() as u32));
        Signal::new(500, &gaps(bits, 36, [2, 4], &[1, 3, 1, 8]).repeat(6))
    }

    /// The Auriol 4-LD5210
    fn auriol(&self) -> Signal {
        let bits = (self.start() << 8 | self.humidity_or(0)) << 1;
        Signal::new(500, &gaps(bits, 37, [2, 4], &[1, 8]).repeat(12))
    }

    fn nexus(&self) -> Signal {
        let bits = self.start() << 8 | self.humidity_or(0);
        Signal::new(500, &gaps(bits, 36, [2, 4], &[1, 8]).repeat(11))
    }

    /// type:4 id:8 low:1 button:1 channel:2 temp:12 humidity:8 and a 1, as the Biltema 84-0820
    fn prologue(&self) -> Signal {
        let bits = 9 << 33
            | self.id << 25
            | u64::from(self.low) << 24
            | (self.channel - 1) << 21
            | self.temp() << 9
            | self.humidity_or(0xCC) << 1
            | 1;
        Signal::new(485, &gaps(bits, 37, [4, 8], &[1, 18]).repeat(7))
    }

    /// id:8 humidity:8 low:1 button:1 channel:2 temp:12 check:8 and a 0, as the Biltema 84-0807. A humidity of 10 is what it
    /// sends when it is too low to measure.
    fn gtwt03(&self) -> Signal {
        let data = self.id << 24
            | self.humidity_or(10) << 16
            | u64::from(self.low) << 15
            | (self.channel - 1) << 12
            | self.temp();
        let bits = (data << 8 | u64::from(gtwt03_check(data as u32))) << 1;
        Signal::new(285, &pulses(bits).repeat(22))
    }

    /// id:8 low:1 button:1 channel:2 temp:12 humidity:8 check:8 and a 0, after the same as a Nexus with 16 more zeros. The
    /// Clas Ohlson 36-6720 and 36-6726 send both without a pause. The symbols fit the pulses, and make the first part 2 %
    /// faster than it should be.
    fn bresser(&self) -> Signal {
        // Tenths of a degree Fahrenheit, plus 900
        let fahrenheit = (i32::from(self.temp_x10) * 9 + if self.temp_x10 < 0 { -2 } else { 2 }) / 5 + 320 + 900;
        let data = self.id << 24
            | u64::from(self.low) << 23
            | self.channel << 20
            | (fahrenheit as u64) << 8
            | self.humidity_or(0);
        let sum = (data as u32)
            .to_be_bytes()
            .iter()
            .fold(0u8, |sum, b| sum.wrapping_add(*b));
        let twin = (self.start() << 8 | self.humidity_or(0)) << 16;
        let doubled = |spans: Vec<usize>| spans.into_iter().map(|s| 2 * s).collect::<Vec<_>>();
        let mut spans = doubled(gaps(twin, 52, [2, 4], &[1, 8])).repeat(10);
        spans.extend(pulses((data << 8 | u64::from(sum)) << 1).repeat(24));
        Signal::new(245, &spans)
    }

    /// const:12 channel:4 id:12 low:1 button:1 type:2 const:4 temp:8 const:8 temp:4 humidity:8, 23 bytes of filler and a
    /// check byte, as the Horisont 193006
    fn emax(&self) -> Signal {
        const FILLER: u8 = 0xAA;
        let temp = (self.temp_x10 + 500) as u64;
        let data = 0xAAA << 52
            | self.channel << 48
            | self.id << 36
            | u64::from(self.low) << 35
            | 0b01 << 32
            | 0xA << 28
            | temp >> 4 << 20
            | u64::from(FILLER) << 12
            | (temp & 0xF) << 8
            | self.humidity_or(0);
        let mut bytes = vec![0xCA, 0xCA, 0x54];
        bytes.extend(data.to_be_bytes());
        bytes.extend([FILLER; 23]);
        bytes.extend([emax_check(data), FILLER]);
        let mut bits = vec![true; 22];
        bits.extend((0..39).map(|i| i % 2 == 1));
        bits.extend(bytes.iter().flat_map(|b| (0..8).rev().map(move |i| b >> i & 1 == 1)));
        bits.extend([false; 15]);
        Signal {
            fsk: true,
            ..Signal::from_symbols(91, bits.repeat(3).into_iter())
        }
    }
}

/// Hundredths to tenths, rounded.
fn tenths(x100: i16) -> i16 {
    ((i32::from(x100) + 5 * i32::from(x100.signum())) / 10) as i16
}

/// Time between two transmissions. Displays listen only when they expect one, so it is that of the real sensors. Recorded ones
/// kept to whole seconds within a few thousandths, such as 57.00 s on average over 1064 from a Horisont 193002.
fn period_ms(id: SensorId, measured: &Measurement) -> i64 {
    let seconds = match id {
        SensorId::Radio(Model::Prologue, _) => [50, 53, 56],
        SensorId::Radio(Model::Bresser, _) => [114, 134, 158],
        // The second one was not measured.
        SensorId::Radio(Model::Emax, _) => [69, 73, 77],
        _ => [57, 67, 79],
    };
    let index = usize::from(channel(id, measured).saturating_sub(1));
    1000 * seconds.get(index).copied().unwrap_or(57)
}

/// What to send, and for how long.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Value {
    pub measured: Measurement,
    /// When it was measured. Negative: before the restart.
    pub updated_ms: i64,
    /// None: send it until it is removed, however old it gets.
    pub max_age_ms: Option<i64>,
}

impl Value {
    fn expired(&self, now_ms: i64) -> bool {
        self.max_age_ms.is_some_and(|max| now_ms - self.updated_ms > max)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sending {
    pub id: SensorId,
    pub value: Value,
    /// Transmissions so far.
    pub sent: u32,
    /// When the next one is planned.
    pub due_ms: i64,
}

/// How a sensor is saved, with times relative to that of saving.
#[derive(Serialize, Deserialize)]
struct Saved {
    id: SensorId,
    temp_x100: i16,
    low: Option<bool>,
    hum: Option<u8>,
    ch: Option<u8>,
    max_ms: Option<i64>,
    sent: u32,
    age_ms: i64,
    due_ms: i64,
}

/// FNV-1a. Memory with random or zeroed content does not pass it.
fn checksum(data: &[u8]) -> u32 {
    data.iter()
        .fold(0x811C_9DC5, |sum, b| (sum ^ u32::from(*b)).wrapping_mul(0x0100_0193))
}

/// The sensors to act as. Times are since the start of the device.
#[derive(Default)]
pub struct Schedule {
    sending: Vec<Sending>,
}

impl Schedule {
    /// A new sensor is sent at once. A new value of a known one waits for its turn, as the period has to stay the same.
    pub fn set(&mut self, id: SensorId, value: Value, now_ms: i64) -> Result<(), String> {
        encode(id, &value.measured)?;
        if value.expired(now_ms) {
            return Err("The value is too old".into());
        }
        self.expire(now_ms);
        if let Some(known) = self.sending.iter_mut().find(|s| s.id == id) {
            known.value = value;
            return Ok(());
        }
        if self.sending.len() >= MAX_SENDING {
            return Err(format!("At most {MAX_SENDING} sensors can be sent"));
        }
        self.sending.push(Sending {
            id,
            value,
            sent: 0,
            due_ms: now_ms,
        });
        Ok(())
    }

    /// Returns whether it was there.
    pub fn remove(&mut self, id: SensorId) -> bool {
        let before = self.sending.len();
        self.sending.retain(|s| s.id != id);
        self.sending.len() < before
    }

    pub fn list(&self) -> &[Sending] {
        &self.sending
    }

    /// Drops the sensors whose value is too old, and returns their IDs.
    pub fn expire(&mut self, now_ms: i64) -> Vec<SensorId> {
        let old = self.sending.iter().filter(|s| s.value.expired(now_ms));
        let expired = old.map(|s| s.id).collect();
        self.sending.retain(|s| !s.value.expired(now_ms));
        expired
    }

    /// The sensor to send now, if it is time for one.
    pub fn due(&mut self, now_ms: i64) -> Option<Sending> {
        let next = self.sending.iter_mut().min_by_key(|s| s.due_ms)?;
        if next.due_ms > now_ms {
            return None;
        }
        // Counted from when it was due, so that delays do not add up.
        let period = period_ms(next.id, &next.value.measured);
        next.due_ms += period;
        if next.due_ms <= now_ms {
            next.due_ms = now_ms + period;
        }
        next.sent += 1;
        Some(next.clone())
    }

    /// For memory that a restart does not clear: checksum, length and JSON, so that another version can read it as well.
    /// `clock_ms` is a clock that runs through restarts.
    pub fn save(&self, now_ms: i64, clock_ms: i64) -> Option<[u8; SAVED_LEN]> {
        let sensors: Vec<_> = self
            .sending
            .iter()
            .map(|s| Saved {
                id: s.id,
                temp_x100: s.value.measured.temp_x100,
                low: s.value.measured.battery_low,
                hum: s.value.measured.humidity,
                ch: s.value.measured.channel,
                max_ms: s.value.max_age_ms,
                sent: s.sent,
                age_ms: now_ms - s.value.updated_ms,
                due_ms: s.due_ms - now_ms,
            })
            .collect();
        let mut saved = [0; SAVED_LEN];
        let mut rest = &mut saved[6..];
        serde_json::to_writer(&mut rest, &(clock_ms, sensors)).ok()?;
        let end = SAVED_LEN - rest.len();
        saved[4..6].copy_from_slice(&((end - 6) as u16).to_le_bytes());
        let sum = checksum(&saved[4..end]);
        saved[..4].copy_from_slice(&sum.to_le_bytes());
        Some(saved)
    }

    /// Goes on in the same rhythm, since displays listen only when they expect a transmission. Those that were due in the
    /// meantime are left out. None: nothing valid was saved, or it is too long ago.
    pub fn restore(saved: &[u8; SAVED_LEN], now_ms: i64, clock_ms: i64) -> Option<Self> {
        let end = 6 + usize::from(u16::from_le_bytes([saved[4], saved[5]]));
        if checksum(saved.get(4..end)?).to_le_bytes() != saved[..4] {
            return None;
        }
        let (saved_at, sensors): (i64, Vec<Saved>) = serde_json::from_slice(&saved[6..end]).ok()?;
        let passed = clock_ms - saved_at;
        if !(0..=MAX_RESTART_MS).contains(&passed) {
            return None;
        }
        let sending = sensors.into_iter().map(|s| {
            let late = (passed - s.due_ms).max(0);
            let measured = Measurement {
                temp_x100: s.temp_x100,
                humidity: s.hum,
                battery_low: s.low,
                channel: s.ch,
            };
            let period = period_ms(s.id, &measured);
            Sending {
                id: s.id,
                value: Value {
                    measured,
                    updated_ms: now_ms - passed - s.age_ms,
                    max_age_ms: s.max_ms,
                },
                sent: s.sent,
                due_ms: now_ms - passed + s.due_ms + (late + period - 1) / period * period,
            }
        });
        Some(Self {
            sending: sending
                // Another version may have sent what this one cannot.
                .filter(|s| encode(s.id, &s.value.measured).is_ok())
                .take(MAX_SENDING)
                .collect(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{
        decoder::{Burst, BurstDecoder, Deglitch, Reading, Span},
        fsk::FskDecoder,
    };

    fn measured(temp_x100: i16) -> Measurement {
        Measurement {
            temp_x100,
            ..Measurement::default()
        }
    }

    /// As it arrives now, for the usual time or until it is removed.
    fn value(measured: Measurement, keep: bool, now_ms: i64) -> Value {
        Value {
            measured,
            updated_ms: now_ms,
            max_age_ms: (!keep).then_some(MAX_AGE_MS),
        }
    }

    fn set(s: &mut Schedule, id: SensorId, measured: Measurement, keep: bool, now_ms: i64) -> Result<(), String> {
        s.set(id, value(measured, keep, now_ms), now_ms)
    }

    fn id(text: &str) -> SensorId {
        text.parse().unwrap()
    }

    fn spans(signal: &Signal) -> Vec<Span> {
        let symbols: Vec<_> = signal
            .symbols
            .iter()
            .flat_map(|b| (0..8).rev().map(move |i| b >> i & 1 == 1))
            .collect();
        symbols
            .chunk_by(|a, b| a == b)
            .map(|run| Span {
                high: run[0],
                us: run.len() as u32 * signal.symbol_us,
            })
            .collect()
    }

    /// What this firmware receives of it: with one decoder, then with the other. A Bresser sends something for both.
    fn receive(signal: &Signal) -> Vec<Burst> {
        let spans = spans(signal);
        if signal.fsk {
            let mut decoder = FskDecoder::default();
            spans.iter().for_each(|s| decoder.push(*s));
            return decoder.take().into_iter().collect();
        }
        let chains = [
            (Deglitch::slow(), BurstDecoder::gaps()),
            (Deglitch::fast(), BurstDecoder::pulses()),
        ];
        let mut bursts = Vec::new();
        for (mut filter, mut decoder) in chains {
            for span in &spans {
                bursts.extend(filter.push(*span).and_then(|clean| decoder.push(clean)));
                // As the receiver does when there are no edges for so long.
                if span.us > 300_000 {
                    bursts.extend(filter.flush().and_then(|rest| decoder.push(rest)));
                    bursts.extend(decoder.flush());
                }
            }
            bursts.extend(filter.flush().and_then(|rest| decoder.push(rest)));
            bursts.extend(decoder.flush());
        }
        bursts.retain(|b| b.best().is_some_and(|(_, copies)| copies >= 3));
        bursts
    }

    /// Packets as received from real sensors, with what was in them.
    const CAPTURED: [(&str, i16, Option<u8>, bool, u8, u128, u32, usize); 14] = [
        // MTX 86-01355, the last one with weak batteries
        ("rubicson-0A", 256, None, false, 1, 0x0A8100F88, 36, 6),
        ("rubicson-0A", 259, None, false, 1, 0x0A8103FA5, 36, 6),
        ("rubicson-E1", 323, None, true, 1, 0xE10143F18, 36, 6),
        ("auriol-8B", 241, Some(33), false, 1, 0x11701E3E42, 37, 12),
        ("auriol-8B", 241, Some(33), false, 2, 0x11721E3E42, 37, 12),
        ("auriol-8B", 259, Some(35), false, 3, 0x1174207E46, 37, 12),
        ("auriol-8B", -11, Some(35), false, 1, 0x1171FEBE46, 37, 12),
        // Clas Ohlson 36-9236
        ("nexus-1-2C", 244, Some(33), false, 1, 0x2C80F4F21, 36, 11),
        // Biltema 84-0820 and 84-0807
        ("prologue-1-96", 268, Some(34), false, 1, 0x132C021845, 37, 7),
        ("gtwt03-3-59", 266, Some(40), false, 3, 0x59_2821_0A59 << 1, 41, 22),
        // Clas Ohlson 36-6726
        ("bresser-1-E0", 260, Some(31), false, 1, 0x1C02D303F5A, 41, 24),
        ("bresser-1-57", 265, Some(92), false, 1, 0x0AE2D42B8D4, 41, 24),
        ("bresser-3-57", 274, Some(91), false, 3, 0x0AE6D62B732, 41, 24),
        // Horisont 193006
        ("emax-1-47B", 258, Some(27), false, 1, 0xAA_A147_B1A2_FAA6_1B4C, 72, 3),
    ];

    #[test]
    fn sends_what_real_sensors_sent() {
        for (sensor, temp_x10, humidity, low, channel, value, len, copies) in CAPTURED {
            let measured = Measurement {
                temp_x100: temp_x10 * 10,
                humidity,
                battery_low: Some(low),
                channel: Some(channel),
            };
            let bursts = receive(&encode(id(sensor), &measured).unwrap());
            let (bits, repeats) = bursts.last().unwrap().best().unwrap();
            assert_eq!((bits.value, bits.len, repeats), (value, len, copies), "{sensor}");
        }
    }

    #[test]
    fn a_bresser_sends_its_reading_as_a_nexus_first() {
        let measured = Measurement {
            humidity: Some(31),
            ..measured(2600)
        };
        let bursts = receive(&encode(id("bresser-1-E0"), &measured).unwrap());
        let (first, copies) = bursts[0].best().unwrap();
        // As recorded from a Clas Ohlson 36-6726, with the zeros after it.
        assert_eq!((first.value, first.len, copies), (0xE08104F1F << 16, 52, 10));
        assert_eq!(bursts.len(), 2);
    }

    #[test]
    fn every_temperature_and_channel_is_received() {
        for model in [
            "rubicson-5A",
            "auriol-5A",
            "nexus-C-5A",
            "prologue-C-5A",
            "gtwt03-C-5A",
            "bresser-C-5A",
            "emax-C-5AF",
        ] {
            for temp_x10 in -500..=700i16 {
                let channel = (temp_x10.rem_euclid(3) + 1) as u8;
                let sensor = id(&model.replace('C', &channel.to_string()));
                let low = temp_x10 % 2 == 0;
                let humidity = temp_x10.rem_euclid(100) as u8 + 1;
                let measured = Measurement {
                    temp_x100: temp_x10 * 10,
                    humidity: Some(humidity),
                    battery_low: Some(low),
                    channel: Some(channel),
                };
                let bursts = receive(&encode(sensor, &measured).unwrap());
                let (bits, copies) = bursts.last().unwrap().best().unwrap();
                let mut reading = Reading::accept(bits, copies).unwrap();
                // Once in 256 times one looks like the other. The registry knows better.
                if model.starts_with("nexus") {
                    reading = reading.as_nexus(bits).unwrap_or(reading);
                } else if model.starts_with("bresser") {
                    reading = reading.as_bresser(bits).unwrap_or(reading);
                }
                assert_eq!(
                    (reading.sensor(), reading.temp_x10, !reading.battery_ok, reading.button),
                    (sensor, temp_x10, low, false)
                );
                if model != "rubicson-5A" {
                    assert_eq!(
                        (reading.humidity, reading.channel),
                        (Some(humidity), channel),
                        "{sensor}"
                    );
                }
            }
        }
    }

    #[test]
    fn none_sends_for_too_long() {
        for sensor in [
            "rubicson-FF",
            "auriol-FF",
            "nexus-1-FF",
            "prologue-1-FF",
            "gtwt03-1-FF",
            "bresser-1-FF",
            "emax-1-FFF",
        ] {
            let full = Measurement {
                humidity: Some(100),
                ..measured(-10)
            };
            let sent = i64::from(encode(id(sensor), &full).unwrap().duration_ms());
            assert!(sent * 1000 < 22 * period_ms(id(sensor), &full), "{sensor}: {sent} ms");
        }
    }

    #[test]
    fn two_in_a_row_are_both_received() {
        let sensors = ["rubicson-5A", "auriol-5A", "nexus-1-5B"];
        for (first, second) in sensors.iter().flat_map(|a| sensors.map(|b| (*a, b))) {
            if first == second {
                continue;
            }
            let mut both = encode(id(first), &measured(2000)).unwrap();
            let pause = PAUSE_MS * 1000 / both.symbol_us / 8;
            both.symbols.extend(vec![0; pause as usize]);
            both.symbols
                .extend(encode(id(second), &measured(2000)).unwrap().symbols);
            let received: Vec<_> = receive(&both)
                .iter()
                .filter_map(|burst| burst.best())
                .filter_map(|(bits, copies)| Reading::accept(bits, copies).ok())
                .map(|reading| reading.sensor())
                .collect();
            assert_eq!(received.len(), 2, "{first}, {second}: {received:?}");
        }
    }

    #[test]
    fn has_the_timing_of_the_real_one() {
        let signal = encode(id("rubicson-0A"), &measured(2560)).unwrap();
        let spans = spans(&signal);
        // The first copy: 36 bits, the extra gap and the end.
        let end: Vec<_> = spans[72..76].iter().map(|s| s.us).collect();
        assert_eq!(end, [500, 1500, 500, 4000]);
        assert!(spans.iter().all(|s| !s.high || s.us == 500));
        assert!((300..700).contains(&signal.duration_ms()));
        // 2 kBaud within 0.2 %
        let (e, m) = signal.rate();
        let baud = f64::from(256 + u32::from(m)) * f64::from(1u32 << e) * 26e6 / f64::from(1 << 28);
        assert!((1996.0..2004.0).contains(&baud), "{baud}");
    }

    #[test]
    fn rounds_to_tenths() {
        for (x100, x10) in [(2106, 211), (2104, 210), (-4, 0), (-5, -1), (-1806, -181), (0, 0)] {
            assert_eq!(tenths(x100), x10);
        }
    }

    #[test]
    fn refuses_what_it_cannot_send() {
        for (sensor, temp_x100, part) in [
            ("rubicson-5A", 7010, "-50 to 70"),
            ("rubicson-5A", -5010, "-50 to 70"),
            ("rubicson-XX", 2000, "of its own"),
            ("bresser-4-5A", 2000, "1 to 3"),
            ("28FF641E8216031C", 2000, "wired"),
        ] {
            let e = set(&mut Schedule::default(), id(sensor), measured(temp_x100), false, 0).unwrap_err();
            assert!(e.contains(part), "{e}");
        }
    }

    #[test]
    fn keeps_the_period() {
        let mut schedule = Schedule::default();
        let (a, b) = (id("rubicson-5A"), id("rubicson-5B"));
        set(&mut schedule, a, measured(2000), false, 1000).unwrap();
        set(&mut schedule, b, measured(500), false, 11_000).unwrap();
        assert_eq!(schedule.due(1000).unwrap().id, a);
        assert_eq!(schedule.due(11_000).unwrap().id, b);
        // A new value does not change when it is sent, and neither does being late.
        set(&mut schedule, a, measured(2100), false, 30_000).unwrap();
        assert_eq!(schedule.due(57_999), None);
        let sent = schedule.due(58_400).unwrap();
        assert_eq!((sent.id, sent.value.measured.temp_x100, sent.sent), (a, 2100, 2));
        assert_eq!(schedule.due(68_000).unwrap().id, b);
        assert_eq!(schedule.due(114_999), None);
        assert_eq!(schedule.due(115_000).unwrap().id, a);
        // After a long pause it is not sent several times in a row.
        assert_eq!(schedule.due(500_000).unwrap().id, b);
        assert_eq!(schedule.due(500_000).unwrap().id, a);
        assert_eq!(schedule.due(500_000), None);
    }

    #[test]
    fn old_values_are_not_sent() {
        let mut schedule = Schedule::default();
        let sensor = id("rubicson-5A");
        set(&mut schedule, sensor, measured(-1800), false, 0).unwrap();
        assert!(schedule.expire(MAX_AGE_MS).is_empty());
        assert_eq!(schedule.expire(MAX_AGE_MS + 1), [sensor]);
        assert_eq!(schedule.due(MAX_AGE_MS + 1), None);
        // One that is too old already does not replace the last one.
        assert!(schedule.set(sensor, value(measured(0), false, 0), 700_000).is_err());
        // It starts again with a new value.
        set(&mut schedule, sensor, measured(-1800), false, 700_000).unwrap();
        assert!(schedule.due(700_000).is_some());
    }

    #[test]
    fn kept_values_are_sent_until_removed() {
        let mut schedule = Schedule::default();
        let sensor = id("rubicson-5A");
        set(&mut schedule, sensor, measured(2100), true, 0).unwrap();
        assert!(schedule.expire(100 * MAX_AGE_MS).is_empty());
        assert!(schedule.due(100 * MAX_AGE_MS).is_some());
        // A source that takes over can fail again.
        set(&mut schedule, sensor, measured(2100), false, 100 * MAX_AGE_MS).unwrap();
        assert_eq!(schedule.expire(102 * MAX_AGE_MS), [sensor]);
    }

    #[test]
    fn keeps_the_rhythm_over_a_restart() {
        let mut before = Schedule::default();
        let (a, b) = (id("rubicson-5A"), id("rubicson-5B"));
        let low = Measurement {
            battery_low: Some(true),
            ..measured(-660)
        };
        set(&mut before, a, low, true, 1000).unwrap();
        before.due(1000).unwrap();
        set(&mut before, b, measured(500), false, 31_000).unwrap();
        before.due(31_000).unwrap();
        // Next are a at 58 s and b at 88 s.
        let saved = before.save(50_000, 7_000_000).unwrap();

        // The new uptime is 2 s when 5 s have passed, so 55 s of the old one.
        let mut after = Schedule::restore(&saved, 2000, 7_005_000).unwrap();
        let [first, second] = after.list() else { panic!() };
        assert_eq!(
            (first.id, first.value.measured, first.value.max_age_ms, first.sent),
            (a, low, None, 1)
        );
        assert_eq!((first.due_ms, first.value.updated_ms), (5000, 1000 - 53_000));
        assert_eq!(
            (second.due_ms, second.value.max_age_ms),
            (88_000 - 53_000, Some(MAX_AGE_MS))
        );
        assert_eq!(after.due(4999), None);
        assert_eq!(after.due(5000).unwrap().sent, 2);
        // The age counts from before the restart.
        let since = 31_000 - 53_000;
        assert!(after.expire(since + MAX_AGE_MS).is_empty());
        assert_eq!(after.expire(since + MAX_AGE_MS + 1), [b]);

        // Missed ones are left out: a was due 58, 115 and 172 s after the first start, and this is at 120 s.
        let after = Schedule::restore(&saved, 2000, 7_070_000).unwrap();
        assert_eq!(after.list()[0].due_ms, 2000 + 172_000 - 120_000);
        // Due at this very moment
        let after = Schedule::restore(&saved, 2000, 7_065_000).unwrap();
        assert_eq!(after.list()[0].due_ms, 2000);
    }

    #[test]
    fn restores_only_what_is_valid() {
        let mut schedule = Schedule::default();
        set(&mut schedule, id("rubicson-5A"), measured(2100), true, 0).unwrap();
        let saved = schedule.save(0, 1000).unwrap();
        assert!(Schedule::restore(&saved, 0, 1000 + MAX_AGE_MS).is_some());
        // Too long ago, or the clock has started again
        assert!(Schedule::restore(&saved, 0, 1001 + MAX_AGE_MS).is_none());
        assert!(Schedule::restore(&saved, 0, 999).is_none());
        // As after power is connected
        for garbage in [[0; SAVED_LEN], [0xFF; SAVED_LEN], [0x55; SAVED_LEN]] {
            assert!(Schedule::restore(&garbage, 0, 1000).is_none());
        }
        let used = saved.iter().rposition(|b| *b != 0).unwrap();
        for i in 0..=used {
            let mut damaged = saved;
            damaged[i] ^= 0x10;
            assert!(Schedule::restore(&damaged, 0, 1000).is_none(), "{i}");
        }
    }

    #[test]
    fn a_full_schedule_can_be_saved() {
        let longest = Sending {
            id: id("prologue-3-5A"),
            value: Value {
                measured: Measurement {
                    battery_low: Some(false),
                    humidity: Some(100),
                    channel: Some(3),
                    ..measured(-5000)
                },
                updated_ms: -(1 << 42),
                max_age_ms: Some(1 << 42),
            },
            sent: u32::MAX,
            due_ms: 57_000,
        };
        let schedule = Schedule {
            sending: vec![longest; MAX_SENDING],
        };
        let saved = schedule.save(0, 1 << 42).unwrap();
        let restored = Schedule::restore(&saved, 0, 1 << 42).unwrap();
        assert_eq!(restored.list(), schedule.list());
    }

    #[test]
    fn only_so_many_at_once() {
        let mut schedule = Schedule::default();
        for n in 0..MAX_SENDING as u32 {
            set(
                &mut schedule,
                SensorId::Radio(Model::Rubicson, n),
                measured(0),
                false,
                0,
            )
            .unwrap();
        }
        assert!(set(&mut schedule, id("rubicson-5A"), measured(0), false, 0).is_err());
        // One that is removed makes room, and so do old ones.
        assert!(schedule.remove(id("rubicson-00")) && !schedule.remove(id("rubicson-00")));
        assert!(set(&mut schedule, id("rubicson-5B"), measured(0), false, 0).is_ok());
        assert!(set(&mut schedule, id("rubicson-5A"), measured(0), false, 0).is_err());
        assert!(set(&mut schedule, id("rubicson-5A"), measured(0), false, MAX_AGE_MS + 1).is_ok());
    }
}
