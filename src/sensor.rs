//! What all sensors have in common: an identity and what they measure.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

use crate::decoder::Reading;

/// The radio protocols this firmware decodes. IDs are unique only within one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Model {
    /// Auriol 4-LD5210
    Auriol,
    /// Sold under several names, Suomen Lämpömittari 7351 among them. Measures only temperature.
    Rubicson,
}

impl Model {
    const ALL: [Self; 2] = [Self::Auriol, Self::Rubicson];

    /// Part of the sensor's ID, its MQTT topic and its name in Home Assistant, so it must never change.
    pub fn tag(self) -> &'static str {
        match self {
            Self::Auriol => "auriol",
            Self::Rubicson => "rubicson",
        }
    }

    /// Manufacturer and model, for Home Assistant.
    pub fn product(self) -> (&'static str, &'static str) {
        match self {
            Self::Auriol => ("Auriol", "4-LD5210"),
            Self::Rubicson => ("Rubicson", "compatible"),
        }
    }

    /// Hex digits in an ID.
    fn digits(self) -> usize {
        match self {
            Self::Auriol | Self::Rubicson => 2,
        }
    }
}

/// Which sensor it is. Written as `auriol-8B` for a radio sensor and as the 16 hex digits of the ROM code, family code
/// first, for a wired one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SensorId {
    Radio(Model, u32),
    Wired(u64),
}

impl SensorId {
    /// From a ROM code as the 1-Wire driver has it, with the family code in the lowest byte.
    pub fn from_rom(rom: u64) -> Self {
        Self::Wired(rom.swap_bytes())
    }

    pub fn wired(self) -> bool {
        matches!(self, Self::Wired(_))
    }

    pub fn has_humidity(self) -> bool {
        matches!(self, Self::Radio(Model::Auriol, _))
    }

    /// Manufacturer and model.
    pub fn product(self) -> (&'static str, &'static str) {
        match self {
            Self::Radio(model, _) => model.product(),
            Self::Wired(_) => ("Maxim", "DS18B20"),
        }
    }
}

impl fmt::Display for SensorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Radio(model, id) => write!(f, "{}-{id:0width$X}", model.tag(), width = model.digits()),
            Self::Wired(rom) => write!(f, "{rom:016X}"),
        }
    }
}

impl FromStr for SensorId {
    type Err = &'static str;

    /// Accepts either case.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        const WRONG: &str = "A sensor ID is like auriol-8B, or the 16 hex digits of a wired sensor";
        let text = text.trim();
        let hex = |digits: &str, count: usize| {
            let valid = digits.len() == count && digits.bytes().all(|b| b.is_ascii_hexdigit());
            valid.then(|| u64::from_str_radix(digits, 16).ok()).flatten()
        };
        let id = match text.rsplit_once('-') {
            Some((tag, digits)) => Model::ALL
                .into_iter()
                .find(|m| m.tag().eq_ignore_ascii_case(tag))
                .and_then(|m| Some(Self::Radio(m, hex(digits, m.digits())? as u32))),
            None => hex(text, 16).map(Self::Wired),
        };
        id.ok_or(WRONG)
    }
}

impl Serialize for SensorId {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for SensorId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(D::Error::custom)
    }
}

/// What a sensor sent, whatever its kind. None: it does not measure this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Measurement {
    /// Hundredths of a degree Celsius.
    pub temp_x100: i16,
    pub humidity: Option<u8>,
    pub battery_low: Option<bool>,
    pub channel: Option<u8>,
}

impl Measurement {
    pub fn celsius(&self) -> f64 {
        f64::from(self.temp_x100) / 100.0
    }
}

impl From<Reading> for Measurement {
    fn from(r: Reading) -> Self {
        Self {
            // 12 bits, so it fits.
            temp_x100: r.temp_x10.saturating_mul(10),
            humidity: r.humidity,
            battery_low: Some(!r.battery_ok),
            channel: Some(r.channel),
        }
    }
}

impl Reading {
    pub fn sensor(&self) -> SensorId {
        SensorId::Radio(self.model, self.id.into())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn ids_have_one_written_form() {
        let radio = SensorId::Radio(Model::Auriol, 0x0B);
        assert_eq!(radio.to_string(), "auriol-0B");
        assert_eq!(" Auriol-0b ".parse(), Ok(radio));
        assert_eq!("rubicson-fb".parse(), Ok(SensorId::Radio(Model::Rubicson, 0xFB)));
        // The driver has the family code 0x28 in the lowest byte.
        let wired = SensorId::from_rom(0xA200_0000_01B8_1C28);
        assert_eq!(wired.to_string(), "281CB801000000A2");
        assert_eq!("281cb801000000a2".parse(), Ok(wired));
        assert!(wired.wired() && !radio.wired());
    }

    #[test]
    fn refuses_other_ids() {
        for bad in [
            "",
            "8B",
            "auriol-",
            "auriol-8",
            "auriol-08B",
            "other-8B",
            "281CB801000000A",
            "+81CB801000000A2",
            "auriol-+B",
        ] {
            assert!(bad.parse::<SensorId>().is_err(), "{bad}");
        }
    }
}
