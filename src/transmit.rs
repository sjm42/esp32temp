//! Acts as wireless sensors: readings to radio signals, and when to send them. No hardware dependencies.

use serde::{Deserialize, Serialize};

use crate::{
    decoder::rubicson_crc,
    sensor::{Measurement, Model, SensorId},
};

/// Each sends for about half a second a minute. The band allows a tenth of the time.
pub const MAX_SENDING: usize = 4;
/// By default, a value older than this is not sent any more, so that a display cannot show it for good. Receivers take a
/// sensor for offline after the same time.
pub const MAX_AGE_MS: i64 = 600_000;
/// The clock for the time without power is not accurate enough to keep the rhythm any longer.
const MAX_RESTART_MS: i64 = 600_000;
/// Room for a saved schedule. Four of the longest entries fit.
pub const SAVED_LEN: usize = 640;

/// A carrier switched on and off, in symbols of equal length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signal {
    pub symbol_us: u32,
    /// Eight symbols in each byte, the first one in the highest bit. 1 is carrier on.
    pub symbols: Vec<u8>,
}

impl Signal {
    /// `spans` are numbers of symbols: carrier on, off, on and so on.
    fn new(symbol_us: u32, spans: &[usize]) -> Self {
        let mut symbols = Vec::with_capacity(spans.iter().sum::<usize>().div_ceil(8));
        let mut count = 0;
        for (i, span) in spans.iter().enumerate() {
            for _ in 0..*span {
                if count % 8 == 0 {
                    symbols.push(0);
                }
                if let Some(last) = symbols.last_mut()
                    && i % 2 == 0
                {
                    *last |= 0x80 >> (count % 8);
                }
                count += 1;
            }
        }
        Self { symbol_us, symbols }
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

/// The transmission of a sensor with this ID, or why there is none.
pub fn encode(id: SensorId, measured: &Measurement) -> Result<Signal, &'static str> {
    match id {
        SensorId::Radio(Model::Rubicson, id) => rubicson(id as u8, measured),
        SensorId::Radio(..) => Err("Only Rubicson sensors, such as rubicson-5A, can be sent so far"),
        SensorId::Any(..) => Err("A sensor to send needs an ID of its own, such as rubicson-5A"),
        SensorId::Wired(_) => Err("A wired sensor cannot be sent as itself. Use an ID such as rubicson-5A"),
    }
}

/// Whether a sensor with this ID can be sent at all, or why not.
pub fn check_id(id: SensorId) -> Result<(), &'static str> {
    encode(id, &Measurement::default()).map(drop)
}

/// As the sensors of the Bright 021295, the Horisont 193002 and the MTX 86-01355 send it. All recorded pulses and gaps are
/// multiples of 500 us.
fn rubicson(id: u8, measured: &Measurement) -> Result<Signal, &'static str> {
    const COPIES: usize = 6;
    /// The gap that these sensors have before the one that ends the packet, both after a pulse.
    const END: [usize; 4] = [1, 3, 1, 8];
    let temp_x10 = tenths(measured.temp_x100);
    if !(-500..=700).contains(&temp_x10) {
        return Err("The temperature must be from -50 to 70 degrees");
    }
    // id:8 battery ok:1 button:1 channel:2 temp:12 const:4
    let data = u32::from(id) << 20
        | u32::from(measured.battery_low != Some(true)) << 19
        | (temp_x10 as u32 & 0xFFF) << 4
        | 0xF;
    let packet = u64::from(data) << 8 | u64::from(rubicson_crc(data));
    let mut spans = Vec::with_capacity(2 * 36 + END.len());
    for i in (0..36).rev() {
        spans.extend([1, if packet >> i & 1 == 1 { 4 } else { 2 }]);
    }
    spans.extend(END);
    Ok(Signal::new(500, &spans.repeat(COPIES)))
}

/// Hundredths to tenths, rounded.
fn tenths(x100: i16) -> i16 {
    ((i32::from(x100) + 5 * i32::from(x100.signum())) / 10) as i16
}

/// Time between two transmissions. Displays may listen only when they expect one, so it is that of the real sensor: 57.00 s
/// on average over 1064 of them from a Horisont 193002.
fn period_ms(_: SensorId) -> i64 {
    57_000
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
        next.due_ms += period_ms(next.id);
        if next.due_ms <= now_ms {
            next.due_ms = now_ms + period_ms(next.id);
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
            let period = period_ms(s.id);
            Sending {
                id: s.id,
                value: Value {
                    measured: Measurement {
                        temp_x100: s.temp_x100,
                        humidity: s.hum,
                        battery_low: s.low,
                        channel: None,
                    },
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
    use crate::decoder::{Burst, BurstDecoder, Deglitch, Reading, Span};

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

    /// What this firmware receives of it.
    fn receive(signal: &Signal) -> Burst {
        let (mut filter, mut decoder) = (Deglitch::slow(), BurstDecoder::gaps());
        for span in spans(signal) {
            if let Some(clean) = filter.push(span) {
                assert_eq!(decoder.push(clean), None);
            }
        }
        if let Some(rest) = filter.flush() {
            assert_eq!(decoder.push(rest), None);
        }
        decoder.flush().unwrap()
    }

    #[test]
    fn sends_what_a_real_rubicson_sent() {
        // Received from an MTX 86-01355, the last one with weak batteries.
        for (sensor, temp_x100, battery_low, value) in [
            ("rubicson-0A", 2560, false, 0x0A8100F88),
            ("rubicson-0A", 2590, false, 0x0A8103FA5),
            ("rubicson-E1", 3230, true, 0xE10143F18),
        ] {
            let measured = Measurement {
                battery_low: Some(battery_low),
                ..measured(temp_x100)
            };
            let burst = receive(&encode(id(sensor), &measured).unwrap());
            assert_eq!(burst.packets.iter().map(|p| p.value).collect::<Vec<_>>(), [value; 6]);
        }
    }

    #[test]
    fn every_temperature_and_id_is_received() {
        for temp_x10 in -500..=700i16 {
            let sensor = SensorId::Radio(Model::Rubicson, temp_x10 as u32 & 0xFF);
            let burst = receive(&encode(sensor, &measured(temp_x10 * 10)).unwrap());
            let (bits, copies) = burst.best().unwrap();
            let reading = Reading::accept(bits, copies).unwrap();
            assert_eq!(
                (reading.sensor(), reading.temp_x10, reading.channel, copies),
                (sensor, temp_x10, 1, 6)
            );
            assert!(reading.battery_ok && !reading.button);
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
            ("auriol-8B", 2000, "Only Rubicson"),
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
            id: id("rubicson-5A"),
            value: Value {
                measured: Measurement {
                    battery_low: Some(false),
                    humidity: Some(100),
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
