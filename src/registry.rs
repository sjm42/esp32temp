//! Everything heard since the start, and which sensors are passed on.

use std::collections::VecDeque;

use serde_json::{Value, json};

use crate::{
    decoder::{Bits, Reading, Reject},
    rfc3339,
    settings::Settings,
};

/// The sensors send every 57 to 79 s, so this is some eight missed transmissions.
pub const OFFLINE_AFTER_S: u64 = 600;
const MAX_HEARD: usize = 40;
const MAX_SENSORS: usize = 32;

/// One received transmission, valid or not.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    pub seq: u32,
    pub at_s: u64,
    pub bits: Bits,
    /// Identical copies, and all copies received.
    pub repeats: usize,
    pub copies: usize,
    pub dbm: i16,
    pub result: Result<Reading, Reject>,
}

/// The latest accepted reading of one sensor.
#[derive(Debug, Clone, PartialEq)]
pub struct Sensor {
    pub reading: Reading,
    pub at_s: u64,
    pub utc: Option<u64>,
    pub dbm: i16,
    pub repeats: usize,
    pub copies: usize,
    pub count: u32,
    /// Between the last two transmissions received.
    pub interval_s: Option<u64>,
}

/// A sensor that is passed on to MQTT, ESPHome and the overview.
#[derive(Debug, Clone, PartialEq)]
pub struct Published {
    pub id: u8,
    pub name: String,
    pub online: bool,
    pub age_s: Option<u64>,
    /// None if a listed sensor has not been heard since the start.
    pub sensor: Option<Sensor>,
}

/// What the receiver measured about a transmission.
#[derive(Debug, Clone, Copy)]
pub struct Reception {
    pub at_s: u64,
    pub utc: Option<u64>,
    pub bits: Bits,
    pub repeats: usize,
    pub copies: usize,
    pub dbm: i16,
}

#[derive(Default)]
pub struct Registry {
    seq: u32,
    accepted: u32,
    heard: VecDeque<Heard>,
    sensors: Vec<Sensor>,
}

impl Registry {
    pub fn record(&mut self, r: Reception) -> Result<Reading, Reject> {
        let result = Reading::accept(r.bits, r.repeats);
        self.seq += 1;
        self.heard.truncate(MAX_HEARD - 1);
        self.heard.push_front(Heard {
            seq: self.seq,
            at_s: r.at_s,
            bits: r.bits,
            repeats: r.repeats,
            copies: r.copies,
            dbm: r.dbm,
            result,
        });
        let reading = result?;
        self.accepted += 1;
        let previous = self
            .sensors
            .iter()
            .position(|s| s.reading.id == reading.id)
            .map(|i| self.sensors.remove(i));
        self.sensors.truncate(MAX_SENSORS - 1);
        // Most recent first, so the longest silent one is dropped when full.
        self.sensors.insert(
            0,
            Sensor {
                reading,
                at_s: r.at_s,
                utc: r.utc,
                dbm: r.dbm,
                repeats: r.repeats,
                copies: r.copies,
                count: previous.as_ref().map_or(0, |p| p.count) + 1,
                interval_s: previous.map(|p| r.at_s.saturating_sub(p.at_s)),
            },
        );
        Ok(reading)
    }

    /// Readings accepted since the start.
    pub fn accepted(&self) -> u32 {
        self.accepted
    }

    /// Listed sensors in the order of the settings, or all sensors heard by ID. Names always come from the settings.
    pub fn published(&self, settings: &Settings, now_s: u64) -> Vec<Published> {
        let find = |id: u8| self.sensors.iter().find(|s| s.reading.id == id);
        let entry = |id: u8, name: Option<&str>| {
            let sensor = find(id).cloned();
            let age_s = sensor.as_ref().map(|s| now_s.saturating_sub(s.at_s));
            Published {
                id,
                name: name.map_or_else(|| format!("Sensor {id:02X}"), Into::into),
                online: age_s.is_some_and(|age| age <= OFFLINE_AFTER_S),
                age_s,
                sensor,
            }
        };
        let mut out: Vec<_> = settings.sensors.iter().map(|s| entry(s.id, Some(&s.name))).collect();
        if settings.accept_any {
            let listed = |id| settings.sensors.iter().any(|s| s.id == id);
            let mut others: Vec<u8> = self.sensors.iter().map(|s| s.reading.id).collect();
            others.retain(|id| !listed(*id));
            others.sort_unstable();
            out.extend(others.into_iter().map(|id| entry(id, None)));
        }
        out
    }

    /// Transmissions after sequence number `since`, newest first.
    pub fn heard_json(&self, settings: &Settings, since: u32, now_s: u64) -> Value {
        let list: Vec<_> = self
            .heard
            .iter()
            .take_while(|h| h.seq > since)
            .map(|h| {
                json!({
                    "seq": h.seq,
                    "age_s": now_s.saturating_sub(h.at_s),
                    "bits": h.bits.len,
                    "hex": h.bits.hex(),
                    "binary": h.bits.binary(),
                    "repeats": h.repeats,
                    "copies": h.copies,
                    "rssi_dbm": h.dbm,
                    "reading": h.result.ok().map(reading_json),
                    "rejected": h.result.err().map(|e| e.to_string()),
                    "listed": h.result.is_ok_and(|r| settings.sensors.iter().any(|s| s.id == r.id)),
                })
            })
            .collect();
        json!({ "seq": self.seq, "heard": list })
    }
}

pub fn celsius(reading: &Reading) -> f64 {
    f64::from(reading.temp_x10) / 10.0
}

fn reading_json(r: Reading) -> Value {
    json!({
        "id": format!("{:02X}", r.id),
        "channel": r.channel,
        "temperature": celsius(&r),
        "humidity": r.humidity,
        "battery_low": !r.battery_ok,
        "button": r.button,
    })
}

impl Published {
    pub fn json(&self) -> Value {
        let mut value = json!({
            "id": format!("{:02X}", self.id),
            "name": self.name,
            "online": self.online,
            "age_s": self.age_s,
        });
        if let (Some(s), Some(map)) = (&self.sensor, value.as_object_mut()) {
            if let Value::Object(reading) = reading_json(s.reading) {
                map.extend(reading);
            }
            map.insert("rssi_dbm".into(), s.dbm.into());
            map.insert("repeats".into(), s.repeats.into());
            map.insert("copies".into(), s.copies.into());
            map.insert("received".into(), s.count.into());
            map.insert("interval_s".into(), s.interval_s.into());
            map.insert("last_heard".into(), s.utc.map(rfc3339).into());
        }
        value
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;
    use crate::settings::NamedSensor;

    /// A captured packet with another ID.
    pub fn reception(id: u8, at_s: u64) -> Reception {
        Reception {
            at_s,
            utc: Some(1_798_156_799),
            bits: Bits {
                value: u128::from(id) << 29 | 0x11F19E42,
                len: 37,
            },
            repeats: 10,
            copies: 11,
            dbm: -72,
        }
    }

    fn listed(ids: &[u8], accept_any: bool) -> Settings {
        Settings {
            accept_any,
            sensors: ids
                .iter()
                .map(|id| NamedSensor {
                    id: *id,
                    name: "Freezer".into(),
                })
                .collect(),
            ..Settings::default()
        }
    }

    #[test]
    fn any_publishes_all_and_listed_only_those() {
        let mut r = Registry::default();
        for (id, at) in [(0x8B, 10), (0x12, 20), (0x8B, 67)] {
            r.record(reception(id, at)).unwrap();
        }
        let ids = |s: &Settings| {
            r.published(s, 70)
                .iter()
                .map(|p| (p.id, p.name.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&listed(&[], true)),
            [(0x12, "Sensor 12".into()), (0x8B, "Sensor 8B".into())]
        );
        assert_eq!(
            ids(&listed(&[0x8B], true)),
            [(0x8B, "Freezer".into()), (0x12, "Sensor 12".into())]
        );
        assert_eq!(ids(&listed(&[0x8B], false)), [(0x8B, "Freezer".into())]);
        let freezer = &r.published(&listed(&[0x8B], false), 70)[0];
        let sensor = freezer.sensor.as_ref().unwrap();
        assert_eq!(
            (sensor.count, sensor.interval_s, sensor.reading.temp_x10),
            (2, Some(57), -116)
        );
    }

    #[test]
    fn silence_means_offline() {
        let mut r = Registry::default();
        let s = listed(&[0x8B], false);
        assert!(!r.published(&s, 5)[0].online, "never heard");
        r.record(reception(0x8B, 100)).unwrap();
        assert!(r.published(&s, 100 + OFFLINE_AFTER_S)[0].online);
        assert!(!r.published(&s, 101 + OFFLINE_AFTER_S)[0].online);
    }

    #[test]
    fn heard_includes_rejected_and_is_bounded() {
        let mut r = Registry::default();
        let s = listed(&[0x8B], false);
        for at in 0..50 {
            let _ = r.record(Reception {
                repeats: 2,
                ..reception(0x8B, at)
            });
        }
        r.record(reception(0x8B, 50)).unwrap();
        let all = r.heard_json(&s, 0, 60);
        assert_eq!(all["heard"].as_array().unwrap().len(), MAX_HEARD);
        assert_eq!(all["heard"][0]["reading"]["temperature"], -11.6);
        assert_eq!(all["heard"][0]["listed"], true);
        assert_eq!(all["heard"][1]["rejected"], "only 2 matching repeats");
        assert_eq!(r.heard_json(&s, 49, 60)["heard"].as_array().unwrap().len(), 2);
        assert_eq!(r.accepted(), 1);
    }

    #[test]
    fn sensors_are_bounded() {
        let mut r = Registry::default();
        for id in 0..=255 {
            r.record(reception(id, u64::from(id))).unwrap();
        }
        assert_eq!(r.published(&listed(&[], true), 300).len(), MAX_SENSORS);
    }
}
