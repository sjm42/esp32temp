//! Values from MQTT topics for the sensors that this device acts as.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    sensor::{Measurement, SensorId},
    unix_time,
};

/// A topic whose value is sent as that of a sensor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Relay {
    pub topic: String,
    pub id: SensorId,
    /// A value older than this is not sent any more.
    #[serde(default = "ten")]
    pub max_age_min: u16,
    /// For an Auriol, whose ID does not have it.
    #[serde(default = "one")]
    pub channel: u8,
}

fn one() -> u8 {
    1
}

fn ten() -> u16 {
    10
}

impl Relay {
    pub fn max_age_ms(&self) -> i64 {
        i64::from(self.max_age_min) * 60_000
    }
}

/// A message: a plain number, or JSON as this firmware and many others publish it. Returns the measurement and its age in
/// seconds. `now` is the Unix time, if known. `retained` is a message that the broker had stored, maybe long ago.
pub fn parse(payload: &[u8], retained: bool, now: Option<u64>) -> Result<(Measurement, u64), &'static str> {
    let value: Value = serde_json::from_slice(payload).map_err(|_| "neither a number nor JSON")?;
    let field = |name| value.get(name).and_then(Value::as_f64);
    let celsius = value
        .as_f64()
        .or_else(|| field("temperature"))
        .ok_or("no number called temperature in it")?;
    let heard = value.get("last_heard").and_then(Value::as_str).and_then(unix_time);
    let age = match (heard, now) {
        (Some(heard), Some(now)) => now.saturating_sub(heard),
        _ if retained => return Err("stored by the broker, and it is unknown how old it is"),
        _ => 0,
    };
    let measured = Measurement {
        // Limited to what the types hold. The schedule refuses what no sensor sends.
        temp_x100: (celsius * 100.0).round() as i16,
        humidity: field("humidity")
            .filter(|h| (0.0..=100.0).contains(h))
            .map(|h| h.round() as u8),
        battery_low: Some(value.get("battery_low").and_then(Value::as_bool).unwrap_or(false)),
        channel: None,
    };
    Ok((measured, age))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// 2026-12-30T08:52:56Z
    const HEARD: u64 = 1_798_620_776;

    #[test]
    fn reads_what_this_firmware_publishes() {
        let payload = br#"{"battery_low":true,"channel":3,"humidity":33,"last_heard":"2026-12-30T08:52:56Z","rssi_dbm":-56,"temperature":-17.4}"#;
        let expected = Measurement {
            temp_x100: -1740,
            humidity: Some(33),
            battery_low: Some(true),
            channel: None,
        };
        for retained in [false, true] {
            assert_eq!(parse(payload, retained, Some(HEARD + 75)), Ok((expected, 75)));
        }
        // The clocks of two devices differ a little.
        assert_eq!(parse(payload, true, Some(HEARD - 2)), Ok((expected, 0)));
        assert_eq!(parse(payload, false, None), Ok((expected, 0)));
        assert!(parse(payload, true, None).is_err());
    }

    #[test]
    fn reads_what_others_publish() {
        for (payload, temp_x100, humidity) in [
            ("21.5", 2150, None),
            (" -4\n", -400, None),
            (
                r#"{"temperature": 21.456, "humidity": 45.6, "battery": 100}"#,
                2146,
                Some(46),
            ),
            (r#"{"temperature": 21, "humidity": null}"#, 2100, None),
            (r#"{"temperature": 21, "humidity": 65535}"#, 2100, None),
            // A wired sensor of this firmware before the clock is set
            (r#"{"temperature": 21.06, "last_heard": null}"#, 2106, None),
        ] {
            let (measured, age) = parse(payload.as_bytes(), false, Some(HEARD)).unwrap();
            assert_eq!(
                (measured.temp_x100, measured.humidity, measured.battery_low, age),
                (temp_x100, humidity, Some(false), 0),
                "{payload}"
            );
            // Nobody knows how old it is.
            assert!(parse(payload.as_bytes(), true, Some(HEARD)).is_err());
        }
    }

    #[test]
    fn refuses_everything_else() {
        for payload in [
            "",
            "offline",
            "21,5",
            "21.5 C",
            "null",
            "[21.5]",
            "{}",
            r#"{"temperature": null}"#,
            r#"{"temperature": "x"}"#,
            "\u{0}",
        ] {
            assert!(parse(payload.as_bytes(), false, Some(HEARD)).is_err(), "{payload}");
        }
    }
}
