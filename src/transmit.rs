//! Acts as wireless sensors: readings to radio signals, and when to send them. No hardware dependencies.

use crate::{
    decoder::rubicson_crc,
    sensor::{Measurement, Model, SensorId},
};

/// Each sends for about half a second a minute. The band allows a tenth of the time.
pub const MAX_SENDING: usize = 4;
/// A value older than this is not sent any more, so that a display cannot show it for good. Receivers take a sensor for
/// offline after the same time.
pub const MAX_AGE_MS: u64 = 600_000;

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
fn period_ms(_: SensorId) -> u64 {
    57_000
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sending {
    pub id: SensorId,
    pub measured: Measurement,
    /// When the value arrived.
    pub updated_ms: u64,
    /// Send it until it is removed, however old it gets.
    pub keep: bool,
    /// Transmissions so far.
    pub sent: u32,
    /// When the next one is planned.
    pub due_ms: u64,
}

/// The sensors to act as. Times are since the start of the device.
#[derive(Default)]
pub struct Schedule {
    sending: Vec<Sending>,
}

impl Schedule {
    /// A new sensor is sent at once. A new value of a known one waits for its turn, as the period has to stay the same.
    /// `keep` is for values typed by someone, which have no source that could fail.
    pub fn set(&mut self, id: SensorId, measured: Measurement, keep: bool, now_ms: u64) -> Result<(), String> {
        encode(id, &measured)?;
        self.expire(now_ms);
        if let Some(known) = self.sending.iter_mut().find(|s| s.id == id) {
            (known.measured, known.keep, known.updated_ms) = (measured, keep, now_ms);
            return Ok(());
        }
        if self.sending.len() >= MAX_SENDING {
            return Err(format!("At most {MAX_SENDING} sensors can be sent"));
        }
        self.sending.push(Sending {
            id,
            measured,
            updated_ms: now_ms,
            keep,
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
    pub fn expire(&mut self, now_ms: u64) -> Vec<SensorId> {
        let old = |s: &Sending| !s.keep && now_ms.saturating_sub(s.updated_ms) > MAX_AGE_MS;
        let expired = self.sending.iter().filter(|s| old(s)).map(|s| s.id).collect();
        self.sending.retain(|s| !old(s));
        expired
    }

    /// The sensor to send now, if it is time for one.
    pub fn due(&mut self, now_ms: u64) -> Option<Sending> {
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
            let e = Schedule::default()
                .set(id(sensor), measured(temp_x100), false, 0)
                .unwrap_err();
            assert!(e.contains(part), "{e}");
        }
    }

    #[test]
    fn keeps_the_period() {
        let mut schedule = Schedule::default();
        let (a, b) = (id("rubicson-5A"), id("rubicson-5B"));
        schedule.set(a, measured(2000), false, 1000).unwrap();
        schedule.set(b, measured(500), false, 11_000).unwrap();
        assert_eq!(schedule.due(1000).unwrap().id, a);
        assert_eq!(schedule.due(11_000).unwrap().id, b);
        // A new value does not change when it is sent, and neither does being late.
        schedule.set(a, measured(2100), false, 30_000).unwrap();
        assert_eq!(schedule.due(57_999), None);
        let sent = schedule.due(58_400).unwrap();
        assert_eq!((sent.id, sent.measured.temp_x100, sent.sent), (a, 2100, 2));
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
        schedule.set(sensor, measured(-1800), false, 0).unwrap();
        assert!(schedule.expire(MAX_AGE_MS).is_empty());
        assert_eq!(schedule.expire(MAX_AGE_MS + 1), [sensor]);
        assert_eq!(schedule.due(MAX_AGE_MS + 1), None);
        // It starts again with a new value.
        schedule.set(sensor, measured(-1800), false, 700_000).unwrap();
        assert!(schedule.due(700_000).is_some());
    }

    #[test]
    fn kept_values_are_sent_until_removed() {
        let mut schedule = Schedule::default();
        let sensor = id("rubicson-5A");
        schedule.set(sensor, measured(2100), true, 0).unwrap();
        assert!(schedule.expire(100 * MAX_AGE_MS).is_empty());
        assert!(schedule.due(100 * MAX_AGE_MS).is_some());
        // A source that takes over can fail again.
        schedule.set(sensor, measured(2100), false, 100 * MAX_AGE_MS).unwrap();
        assert_eq!(schedule.expire(102 * MAX_AGE_MS), [sensor]);
    }

    #[test]
    fn only_so_many_at_once() {
        let mut schedule = Schedule::default();
        for n in 0..MAX_SENDING as u32 {
            schedule
                .set(SensorId::Radio(Model::Rubicson, n), measured(0), false, 0)
                .unwrap();
        }
        assert!(schedule.set(id("rubicson-5A"), measured(0), false, 0).is_err());
        // One that is removed makes room, and so do old ones.
        assert!(schedule.remove(id("rubicson-00")) && !schedule.remove(id("rubicson-00")));
        assert!(schedule.set(id("rubicson-5B"), measured(0), false, 0).is_ok());
        assert!(schedule.set(id("rubicson-5A"), measured(0), false, 0).is_err());
        assert!(
            schedule
                .set(id("rubicson-5A"), measured(0), false, MAX_AGE_MS + 1)
                .is_ok()
        );
    }
}
