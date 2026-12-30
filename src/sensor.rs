//! What all sensors have in common: an identity and what they measure.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

use crate::decoder::Reading;

/// Written in place of the digits, however many there are.
const ANY: &str = "XX";
/// Where the channel is in the number of a sensor, if it is part of the ID.
const CHANNEL_SHIFT: u32 = 16;

/// The radio protocols this firmware decodes. IDs are unique only within one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Model {
    /// Auriol 4-LD5210
    Auriol,
    /// Sold under several names, Suomen Lämpömittari 7351 among them. Measures only temperature.
    Rubicson,
    /// Sold under several names, Biltema 84-0820 among them. Some measure no humidity.
    Prologue,
    /// Globaltronics GT-WT-03, sold under several names, Biltema 84-0807 among them
    GtWt03,
    /// Sold under several names, Clas Ohlson 36-9236 among them. Some measure no humidity.
    Nexus,
    /// Bresser 3CH and others, Clas Ohlson 36-6720 among them
    Bresser,
    /// Sold under several names, Altronics X7064A and Horisont 193006 among them
    Emax,
}

impl Model {
    const ALL: [Self; 7] = [
        Self::Bresser,
        Self::Nexus,
        Self::Auriol,
        Self::Rubicson,
        Self::Prologue,
        Self::GtWt03,
        Self::Emax,
    ];

    /// Part of the sensor's ID, which is in the settings and, without a name, in MQTT topics. So it must never change.
    pub fn tag(self) -> &'static str {
        match self {
            Self::Auriol => "auriol",
            Self::Rubicson => "rubicson",
            Self::Prologue => "prologue",
            Self::GtWt03 => "gtwt03",
            Self::Nexus => "nexus",
            Self::Bresser => "bresser",
            Self::Emax => "emax",
        }
    }

    /// Manufacturer and model, for Home Assistant.
    pub fn product(self) -> (&'static str, &'static str) {
        match self {
            Self::Auriol => ("Auriol", "4-LD5210"),
            Self::Rubicson => ("Rubicson", "compatible"),
            Self::Prologue => ("Prologue", "compatible"),
            Self::GtWt03 => ("Globaltronics", "GT-WT-03 compatible"),
            Self::Nexus => ("Nexus", "compatible"),
            Self::Bresser => ("Bresser", "3CH compatible"),
            Self::Emax => ("Emax", "compatible"),
        }
    }

    /// Whether the channel is part of the ID. A Prologue often chooses another ID when it starts, from only a few, so that
    /// two of them can have the same. A GT-WT-03 and a Bresser keep their own, but there are only 256. An Emax and a Nexus
    /// choose another one with new batteries, and then only the channel tells two of them apart.
    fn by_channel(self) -> bool {
        matches!(
            self,
            Self::Prologue | Self::GtWt03 | Self::Nexus | Self::Emax | Self::Bresser
        )
    }

    /// Whether it chooses another ID when it starts. An Auriol keeps its own.
    fn changes_id(self) -> bool {
        matches!(self, Self::Prologue | Self::Rubicson | Self::Nexus | Self::Emax)
    }

    /// Hex digits in an ID.
    fn digits(self) -> usize {
        match self {
            Self::Auriol | Self::Rubicson | Self::Prologue | Self::GtWt03 | Self::Nexus | Self::Bresser => 2,
            Self::Emax => 3,
        }
    }
}

/// Which sensor it is. Written as `auriol-8B` or, with its channel, `prologue-1-8B` for a radio sensor, and as the 16 hex
/// digits of the ROM code, family code first, for a wired one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SensorId {
    /// The channel, if it is part of the ID, is above the lowest 16 bits.
    Radio(Model, u32),
    /// Whichever sensor of a model is on a channel, written as `prologue-1-XX`, or on any channel if that is not part of the
    /// ID, written as `rubicson-XX`. Only in the settings: nothing sends it. Home Assistant allows no `*` or `?` in its
    /// topics.
    Any(Model, Option<u8>),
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

    /// Whether a sensor with the ID `heard` is this one.
    pub fn covers(self, heard: Self) -> bool {
        self == heard || heard.any() == Some(self)
    }

    /// The ID for whichever sensor is in the place of this one, if there is such an ID.
    pub fn any(self) -> Option<Self> {
        match self {
            Self::Radio(model, id) if model.by_channel() => Some(Self::Any(model, Some((id >> CHANNEL_SHIFT) as u8))),
            Self::Radio(model, _) if model.changes_id() => Some(Self::Any(model, None)),
            _ => None,
        }
    }

    /// Of those that have it in the ID.
    pub fn channel(self) -> Option<u8> {
        match self {
            Self::Radio(model, id) if model.by_channel() => Some((id >> CHANNEL_SHIFT) as u8),
            Self::Any(_, channel) => channel,
            _ => None,
        }
    }

    pub fn has_humidity(self) -> bool {
        match self {
            Self::Radio(model, _) | Self::Any(model, _) => model != Model::Rubicson,
            Self::Wired(_) => false,
        }
    }

    /// Whether some sensors of this kind send a wrong humidity. It is then passed on only if the settings say so.
    ///
    /// Those Bresser compatible ones have no channel switch and are always on channel 1.
    pub fn humidity_unverified(self) -> bool {
        match self {
            Self::Radio(Model::Bresser, id) => id >> CHANNEL_SHIFT == 1,
            Self::Any(Model::Bresser, channel) => channel == Some(1),
            _ => false,
        }
    }

    /// Manufacturer and model.
    pub fn product(self) -> (&'static str, &'static str) {
        match self {
            Self::Radio(model, _) | Self::Any(model, _) => model.product(),
            Self::Wired(_) => ("Maxim", "DS18B20"),
        }
    }
}

impl fmt::Display for SensorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Radio(model, id) if model.by_channel() => {
                let width = model.digits();
                write!(f, "{}-{}-{:0width$X}", model.tag(), id >> CHANNEL_SHIFT, id & 0xFFFF)
            }
            Self::Any(model, channel) => {
                write!(f, "{}-", model.tag())?;
                if let Some(channel) = channel {
                    write!(f, "{channel}-")?;
                }
                f.write_str(ANY)
            }
            Self::Radio(model, id) => write!(f, "{}-{id:0width$X}", model.tag(), width = model.digits()),
            Self::Wired(rom) => write!(f, "{rom:016X}"),
        }
    }
}

impl FromStr for SensorId {
    type Err = &'static str;

    /// Accepts either case.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        const WRONG: &str =
            "A sensor ID is like auriol-8B, prologue-1-8B or prologue-1-XX, or the 16 hex digits of a wired sensor";
        let text = text.trim();
        let hex = |digits: &str, count: usize| {
            let valid = digits.len() == count && digits.bytes().all(|b| b.is_ascii_hexdigit());
            valid.then(|| u64::from_str_radix(digits, 16).ok()).flatten()
        };
        let radio = |model: Model, rest: &str| {
            let any = |digits: &str| digits.eq_ignore_ascii_case(ANY);
            if !model.by_channel() {
                if model.changes_id() && any(rest) {
                    return Some(Self::Any(model, None));
                }
                return Some(Self::Radio(model, hex(rest, model.digits())? as u32));
            }
            let (channel, digits) = rest.split_once('-')?;
            let channel = hex(channel, 1).filter(|c| (1..=4).contains(c))? as u8;
            if any(digits) {
                return Some(Self::Any(model, Some(channel)));
            }
            Some(Self::Radio(
                model,
                u32::from(channel) << CHANNEL_SHIFT | hex(digits, model.digits())? as u32,
            ))
        };
        let id = match text.split_once('-') {
            Some((tag, rest)) => Model::ALL
                .into_iter()
                .find(|m| m.tag().eq_ignore_ascii_case(tag))
                .and_then(|m| radio(m, rest)),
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
        let channel = if self.model.by_channel() { self.channel } else { 0 };
        SensorId::Radio(self.model, u32::from(channel) << CHANNEL_SHIFT | u32::from(self.id))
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
        let prologue = SensorId::Radio(Model::Prologue, 0x2_000B);
        assert_eq!(prologue.to_string(), "prologue-2-0B");
        assert_eq!("prologue-2-0b".parse(), Ok(prologue));
        let any = SensorId::Any(Model::Prologue, Some(2));
        assert_eq!(any.to_string(), "prologue-2-XX");
        assert_eq!("Prologue-2-xx".parse(), Ok(any));
        let any = SensorId::Any(Model::Rubicson, None);
        assert_eq!(any.to_string(), "rubicson-XX");
        assert_eq!("rubicson-xx".parse(), Ok(any));
        assert!(!any.has_humidity());
        let gtwt03 = SensorId::Radio(Model::GtWt03, 0x3_0059);
        assert_eq!(gtwt03.to_string(), "gtwt03-3-59");
        assert_eq!("gtwt03-3-59".parse(), Ok(gtwt03));
        let emax = SensorId::Radio(Model::Emax, 0x1_047B);
        assert_eq!(emax.to_string(), "emax-1-47B");
        assert_eq!("emax-1-47b".parse(), Ok(emax));
        assert_eq!(emax.any().map(|a| a.to_string()).as_deref(), Some("emax-1-XX"));
        assert_eq!("emax-1-xx".parse(), Ok(SensorId::Any(Model::Emax, Some(1))));
        // The driver has the family code 0x28 in the lowest byte.
        let wired = SensorId::from_rom(0xA200_0000_01B8_1C28);
        assert_eq!(wired.to_string(), "281CB801000000A2");
        assert_eq!("281cb801000000a2".parse(), Ok(wired));
        assert!(wired.wired() && !radio.wired());
    }

    #[test]
    fn a_channel_covers_its_sensors_only() {
        let id = |text: &str| text.parse::<SensorId>().unwrap();
        let any = id("prologue-1-XX");
        assert!(any.covers(id("prologue-1-96")) && any.covers(id("prologue-1-69")));
        assert!(!any.covers(id("prologue-2-96")) && !any.covers(id("auriol-96")));
        assert!(id("prologue-1-96").covers(id("prologue-1-96")));
        assert!(!id("prologue-1-96").covers(id("prologue-1-69")));
        assert_eq!(id("auriol-8B").any(), None);
        let any = id("rubicson-XX");
        assert!(any.covers(id("rubicson-9B")) && !any.covers(id("auriol-9B")));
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
            "auriol-XX",
            "auriol-1-8B",
            "rubicson-1-XX",
            "rubicson-X8",
            "prologue-8B",
            "prologue-XX",
            "prologue-0-8B",
            "prologue-5-XX",
            "prologue-1-X8",
            "prologue-1-*",
            "emax-47B",
            "emax-1-7B",
            "emax-1-XXX",
        ] {
            assert!(bad.parse::<SensorId>().is_err(), "{bad}");
        }
    }
}
