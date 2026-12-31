//! The latest reading of every sensor, everything heard by radio, and which sensors are passed on.

use std::collections::VecDeque;

use serde_json::{Value, json};

use crate::{
    decoder::{Bits, Reading, Reject},
    rfc3339,
    sensor::{Measurement, Model, SensorId},
    settings::{NamedSensor, Settings},
};

/// For radio sensors. They send every 50 to 158 s, so this is at least three missed transmissions.
pub const OFFLINE_AFTER_S: u64 = 600;
const MAX_HEARD: usize = 40;
/// At most 1.4 s were seen between the two forms of a Bresser's reading.
const TWIN_WITHIN_S: u64 = 3;
/// Of each kind, so that a busy radio band cannot push out the wired ones.
const MAX_SENSORS: usize = 32;

/// One received transmission, valid or not.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    pub seq: u32,
    pub at_s: u64,
    pub utc: Option<u64>,
    pub bits: Bits,
    /// Identical copies, and all copies received.
    pub repeats: usize,
    pub copies: usize,
    pub dbm: i16,
    pub result: Result<Reading, Reject>,
}

/// How a reading arrived.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Link {
    Radio { dbm: i16, repeats: usize, copies: usize },
    Wired { gpio: u8 },
}

/// The latest accepted reading of one sensor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sensor {
    pub id: SensorId,
    pub measured: Measurement,
    pub link: Link,
    pub at_s: u64,
    pub utc: Option<u64>,
    pub count: u32,
    /// Between the last two readings.
    pub interval_s: Option<u64>,
}

/// A sensor that is passed on to MQTT, ESPHome and the overview.
#[derive(Debug, Clone, PartialEq)]
pub struct Published {
    pub id: SensorId,
    /// What it is called in MQTT and ESPHome: by its name in the settings, otherwise by its ID.
    pub key: String,
    pub name: String,
    /// Whether it is in the settings.
    pub named: bool,
    /// Whether it has a humidity that is passed on.
    pub humidity: bool,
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
    /// Most recent first.
    radio: Vec<Sensor>,
    wired: Vec<Sensor>,
    /// Announced to the broker before the last restart, and not heard since.
    remembered: Vec<SensorId>,
}

impl Registry {
    /// A transmission received by radio.
    pub fn record(&mut self, r: Reception) -> Result<Reading, Reject> {
        let result = if Reading::bresser_twin(r.bits).is_some_and(|twin| self.known(twin.sensor(), r.at_s)) {
            Err(Reject::Twin)
        } else {
            Reading::accept(r.bits, r.repeats)
                .and_then(|reading| self.nexus_or_rubicson(self.gtwt03_or_bresser(reading, &r), &r))
        };
        if let Ok(reading) = result
            && reading.model == Model::Bresser
        {
            self.forget_twin(reading, r.at_s);
        }
        self.seq += 1;
        self.heard.truncate(MAX_HEARD - 1);
        self.heard.push_front(Heard {
            seq: self.seq,
            at_s: r.at_s,
            utc: r.utc,
            bits: r.bits,
            repeats: r.repeats,
            copies: r.copies,
            dbm: r.dbm,
            result,
        });
        let reading = result?;
        let link = Link::Radio {
            dbm: r.dbm,
            repeats: r.repeats,
            copies: r.copies,
        };
        self.store(reading.sensor(), reading.into(), link, r.at_s, r.utc);
        Ok(reading)
    }

    fn known(&self, id: SensorId, now_s: u64) -> bool {
        let mut sensors = self.radio.iter();
        sensors.any(|s| s.id == id && now_s.saturating_sub(s.at_s) <= OFFLINE_AFTER_S)
    }

    /// Drops the other form of a Bresser's reading, heard just before it. A sensor heard for the first time was taken for a Nexus
    /// or a Rubicson then.
    fn forget_twin(&mut self, reading: Reading, now_s: u64) {
        let is_twin = |h: &Heard| {
            now_s.saturating_sub(h.at_s) <= TWIN_WITHIN_S
                && Reading::bresser_twin(h.bits)
                    .is_some_and(|t| t.sensor() == reading.sensor() && t.temp_x10.abs_diff(reading.temp_x10) <= 1)
        };
        if let Some(i) = self.heard.iter().position(is_twin)
            && let Some(twin) = self.heard.remove(i)
            && let Ok(mistaken) = twin.result
        {
            self.radio.retain(|s| s.id != mistaken.sensor() || s.count > 1);
        }
    }

    /// A packet can fit both by chance. A sensor heard lately tells which one it is.
    fn gtwt03_or_bresser(&self, reading: Reading, r: &Reception) -> Reading {
        match reading.as_bresser(r.bits) {
            Some(bresser) if self.known(bresser.sensor(), r.at_s) && !self.known(reading.sensor(), r.at_s) => bresser,
            _ => reading,
        }
    }

    /// These two differ only in the last byte, which can fit both by chance. A sensor heard lately tells which one it is.
    fn nexus_or_rubicson(&self, reading: Reading, r: &Reception) -> Result<Reading, Reject> {
        let known = |id| self.known(id, r.at_s);
        if let Some(nexus) = reading.as_nexus(r.bits)
            && known(nexus.sensor())
        {
            return Ok(nexus);
        }
        let rubicson = Reading {
            model: Model::Rubicson,
            ..reading
        };
        if reading.model == Model::Nexus && known(rubicson.sensor()) && !known(reading.sensor()) {
            return Err(Reject::Checksum);
        }
        Ok(reading)
    }

    /// A reading of a wired sensor, in hundredths of a degree.
    pub fn record_wired(&mut self, id: SensorId, gpio: u8, temp_x100: i16, at_s: u64, utc: Option<u64>) {
        let measured = Measurement {
            temp_x100,
            ..Measurement::default()
        };
        self.store(id, measured, Link::Wired { gpio }, at_s, utc);
    }

    fn store(&mut self, id: SensorId, measured: Measurement, link: Link, at_s: u64, utc: Option<u64>) {
        self.accepted += 1;
        self.remembered.retain(|known| *known != id);
        let sensors = if id.wired() { &mut self.wired } else { &mut self.radio };
        let previous = sensors.iter().position(|s| s.id == id).map(|i| sensors.remove(i));
        // The longest silent one is dropped when full.
        sensors.truncate(MAX_SENSORS - 1);
        sensors.insert(
            0,
            Sensor {
                id,
                measured,
                link,
                at_s,
                utc,
                count: previous.map_or(0, |p| p.count) + 1,
                interval_s: previous.map(|p| at_s.saturating_sub(p.at_s)),
            },
        );
    }

    /// A sensor without a name that was passed on before the last restart. It is offline until it is heard.
    pub fn remember(&mut self, id: SensorId) {
        let mut heard = self.wired.iter().chain(&self.radio).map(|s| s.id);
        if self.remembered.len() < MAX_SENSORS && !self.remembered.contains(&id) && !heard.any(|known| known == id) {
            self.remembered.push(id);
        }
    }

    /// Drops a sensor until it is heard again. Returns whether there was one.
    pub fn forget(&mut self, id: SensorId) -> bool {
        let count = |r: &Self| r.wired.len() + r.radio.len() + r.remembered.len();
        let before = count(self);
        self.wired.retain(|s| s.id != id);
        self.radio.retain(|s| s.id != id);
        self.remembered.retain(|known| *known != id);
        count(self) < before
    }

    /// Readings accepted since the start.
    pub fn accepted(&self) -> u32 {
        self.accepted
    }

    /// Listed sensors in the order of the settings, then the others by ID: every wired one, and those heard by radio if
    /// any is accepted. Names always come from the settings.
    pub fn published(&self, settings: &Settings, now_s: u64) -> Vec<Published> {
        let all = || self.wired.iter().chain(&self.radio);
        let entry = |id: SensorId, named: Option<(&NamedSensor, String)>| {
            let humidity =
                id.has_humidity() && (!id.humidity_unverified() || named.as_ref().is_some_and(|n| n.0.humidity));
            // One listed by itself is not also the one that `XX` stands for.
            let mut sensor = all()
                .find(|s| s.id == id || id.covers(s.id) && !settings.sensors.iter().any(|other| other.id == s.id))
                .copied();
            if let Some(sensor) = sensor.as_mut().filter(|_| !humidity) {
                sensor.measured.humidity = None;
            }
            let age_s = sensor.map(|s| now_s.saturating_sub(s.at_s));
            let limit = if id.wired() {
                settings.wired.offline_after_s()
            } else {
                OFFLINE_AFTER_S
            };
            let is_named = named.is_some();
            let (name, key) =
                named.map_or_else(|| (default_name(id), id.to_string()), |(s, key)| (s.name.clone(), key));
            Published {
                id,
                key,
                name,
                named: is_named,
                humidity,
                online: age_s.is_some_and(|age| age <= limit),
                age_s,
                sensor,
            }
        };
        let named = settings.sensors.iter().zip(settings.keys());
        let mut out: Vec<_> = named.map(|(s, key)| entry(s.id, Some((s, key)))).collect();
        let listed = |id| settings.sensors.iter().any(|s| s.id.covers(id));
        let mut others: Vec<_> = all().map(|s| s.id).chain(self.remembered.iter().copied()).collect();
        others.retain(|id| (id.wired() || settings.accept_any) && !listed(*id));
        others.sort_unstable();
        out.extend(others.into_iter().map(|id| entry(id, None)));
        out
    }

    /// Transmissions after sequence number `since`, newest first, as the pieces of a JSON text.
    pub fn heard_json(&self, settings: &Settings, since: u32, now_s: u64) -> Vec<String> {
        json_list(
            format!("{{\"seq\":{},\"heard\":[", self.seq),
            self.heard.iter().take_while(|h| h.seq > since).map(|h| {
                let named = h.result.ok().and_then(|r| given(settings, r.sensor()));
                let trusted = named.is_some_and(|s| s.humidity);
                json!({
                    "seq": h.seq,
                    "age_s": now_s.saturating_sub(h.at_s),
                    "heard_at": h.utc.map(rfc3339),
                    "bits": h.bits.len,
                    "hex": h.bits.hex(),
                    "binary": h.bits.binary(),
                    "repeats": h.repeats,
                    "copies": h.copies,
                    "rssi_dbm": h.dbm,
                    "reading": h.result.ok().map(|r| reading_json(r, trusted)),
                    "rejected": h.result.err().map(|e| e.to_string()),
                    "listed": named.is_some(),
                    "name": named.map(|s| &s.name),
                })
            }),
        )
    }
}

/// A list as the pieces of a JSON text. All of it as one `Value` would need more memory than the device has.
fn json_list(start: String, items: impl Iterator<Item = Value>) -> Vec<String> {
    let mut pieces = vec![start];
    for (i, item) in items.enumerate() {
        let comma = if i == 0 { "" } else { "," };
        let mut piece = format!("{comma}{item}");
        piece.shrink_to_fit();
        pieces.push(piece);
    }
    pieces.push("]}".into());
    pieces
}

pub fn sensors_json(list: &[Published]) -> Vec<String> {
    json_list("{\"sensors\":[".into(), list.iter().map(Published::json))
}

/// Its entry in the settings. That of the sensor itself comes before that of whichever is on its channel.
fn given(settings: &Settings, id: SensorId) -> Option<&NamedSensor> {
    let mut sensors = settings.sensors.iter();
    let own = sensors.clone().find(|s| s.id == id);
    own.or_else(|| sensors.find(|s| s.id.covers(id)))
}

fn default_name(id: SensorId) -> String {
    match id {
        SensorId::Radio(model, _) | SensorId::Any(model, _) => {
            let id = id.to_string();
            let digits = id.split_once('-').unwrap_or_default().1;
            format!("{} {digits}", model.product().0)
        }
        SensorId::Wired(_) => format!("DS18B20 {id}"),
    }
}

/// A humidity that may be wrong has a name of its own, unless the settings say that it is right.
fn reading_json(r: Reading, trusted: bool) -> Value {
    let mut measured = Measurement::from(r);
    let unverified = measured
        .humidity
        .take_if(|_| r.sensor().humidity_unverified() && !trusted);
    let mut value = measurement_json(&measured);
    if let Some(humidity) = unverified {
        value["humidity_unverified"] = humidity.into();
    }
    value["id"] = r.sensor().to_string().into();
    value["button"] = r.button.into();
    if let Some(any) = r.sensor().any() {
        value["any_id"] = any.to_string().into();
    }
    value
}

/// Only what the sensor measures.
pub fn measurement_json(m: &Measurement) -> Value {
    let mut value = json!({ "temperature": m.celsius() });
    let mut add = |key: &str, field: Option<Value>| {
        if let Some(field) = field {
            value[key] = field;
        }
    };
    add("humidity", m.humidity.map(Into::into));
    add("battery_low", m.battery_low.map(Into::into));
    add("channel", m.channel.map(Into::into));
    value
}

impl Published {
    pub fn json(&self) -> Value {
        let mut value = self.sensor.map_or_else(|| json!({}), |s| measurement_json(&s.measured));
        value["id"] = self.id.to_string().into();
        value["name"] = self.name.as_str().into();
        value["named"] = self.named.into();
        value["source"] = if self.id.wired() { "wired" } else { "radio" }.into();
        value["online"] = self.online.into();
        value["age_s"] = self.age_s.into();
        if let Some(s) = &self.sensor {
            match s.link {
                Link::Radio { dbm, repeats, copies } => {
                    value["rssi_dbm"] = dbm.into();
                    value["repeats"] = repeats.into();
                    value["copies"] = copies.into();
                }
                Link::Wired { gpio } => value["gpio"] = gpio.into(),
            }
            value["received"] = s.count.into();
            value["interval_s"] = s.interval_s.into();
            value["last_heard"] = s.utc.map(rfc3339).into();
        }
        value
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;
    use crate::decoder::Coding;

    fn parse(pieces: &[String]) -> Value {
        serde_json::from_str(&pieces.concat()).unwrap()
    }

    pub const WIRED: SensorId = SensorId::Wired(0x281C_B801_0000_00A2);

    pub fn radio(id: u8) -> SensorId {
        SensorId::Radio(Model::Auriol, id.into())
    }

    /// A captured packet with another ID.
    pub fn reception(id: u8, at_s: u64) -> Reception {
        Reception {
            at_s,
            utc: Some(1_798_156_799),
            bits: Bits {
                value: u128::from(id) << 29 | 0x11F19E42,
                len: 37,
                ..Bits::default()
            },
            repeats: 10,
            copies: 11,
            dbm: -72,
        }
    }

    /// As received from a Suomen Lämpömittari 7351.
    pub fn rubicson(at_s: u64) -> Reception {
        Reception {
            bits: Bits {
                value: 0xFB8101FBE,
                len: 36,
                ..Bits::default()
            },
            ..reception(0, at_s)
        }
    }

    /// As received from a Biltema 84-0820, on channel 1 and with another ID.
    fn prologue(id: u8, at_s: u64) -> Reception {
        Reception {
            bits: Bits {
                value: 0x1200021845 | u128::from(id) << 25,
                len: 37,
                coding: Coding::LongGaps,
            },
            ..reception(0, at_s)
        }
    }

    fn listed(ids: &[u8], accept_any: bool) -> Settings {
        Settings {
            accept_any,
            sensors: ids
                .iter()
                .map(|id| NamedSensor {
                    id: radio(*id),
                    name: "Freezer".into(),
                    humidity: false,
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
                .map(|p| (p.id.to_string(), p.name.clone()))
                .collect::<Vec<_>>()
        };
        let named =
            |list: &[(&str, &str)]| -> Vec<_> { list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() };
        assert_eq!(
            ids(&listed(&[], true)),
            named(&[("auriol-12", "Auriol 12"), ("auriol-8B", "Auriol 8B")])
        );
        assert_eq!(
            ids(&listed(&[0x8B], true)),
            named(&[("auriol-8B", "Freezer"), ("auriol-12", "Auriol 12")])
        );
        assert_eq!(ids(&listed(&[0x8B], false)), named(&[("auriol-8B", "Freezer")]));
        let freezer = &r.published(&listed(&[0x8B], false), 70)[0];
        let sensor = freezer.sensor.as_ref().unwrap();
        assert_eq!(
            (sensor.count, sensor.interval_s, sensor.measured.temp_x100),
            (2, Some(57), -1160)
        );
    }

    #[test]
    fn wired_sensors_are_always_passed_on() {
        let mut r = Registry::default();
        r.record(reception(0x8B, 10)).unwrap();
        r.record_wired(WIRED, 4, -1231, 10, None);
        let mut s = listed(&[], false);
        let all = r.published(&s, 20);
        assert_eq!(all.len(), 1);
        assert_eq!(
            all[0].json(),
            json!({"id": "281CB801000000A2", "name": "DS18B20 281CB801000000A2", "named": false, "source": "wired", "gpio": 4,
                   "temperature": -12.31, "online": true, "age_s": 10, "received": 1, "interval_s": null,
                   "last_heard": null})
        );
        s.sensors.push(NamedSensor {
            id: WIRED,
            name: "Boiler".into(),
            humidity: false,
        });
        s.wired.interval_s = 10;
        assert_eq!(r.published(&s, 60)[0].name, "Boiler");
        assert!(r.published(&s, 60)[0].online);
        assert!(!r.published(&s, 61)[0].online, "after two missed readings");
    }

    #[test]
    fn a_sensor_can_be_forgotten() {
        let any = listed(&[], true);
        let ids =
            |r: &Registry, s: &Settings| -> Vec<_> { r.published(s, 700).iter().map(|p| (p.id, p.online)).collect() };
        let mut r = Registry::default();
        r.record(reception(0x12, 10)).unwrap();
        r.record_wired(WIRED, 4, 2100, 10, None);
        assert_eq!(ids(&r, &any), [(radio(0x12), false), (WIRED, false)]);
        assert!(r.forget(radio(0x12)) && r.forget(WIRED));
        assert!(!r.forget(WIRED), "not twice");
        assert_eq!(ids(&r, &any), []);
        r.record(reception(0x12, 690)).unwrap();
        assert_eq!(ids(&r, &any), [(radio(0x12), true)], "until it is heard again");
    }

    #[test]
    fn sensors_from_before_the_restart_are_offline() {
        let any = listed(&[], true);
        let mut r = Registry::default();
        r.record(reception(0x12, 10)).unwrap();
        for id in [0x12, 0x8B, 0x8B] {
            r.remember(radio(id));
        }
        let all = r.published(&any, 20);
        let shown: Vec<_> = all.iter().map(|p| (p.id, p.online, p.age_s)).collect();
        assert_eq!(shown, [(radio(0x12), true, Some(10)), (radio(0x8B), false, None)]);
        assert_eq!(
            r.published(&listed(&[], false), 20).len(),
            0,
            "only named ones are accepted"
        );
        let named = r.published(&listed(&[0x8B], true), 20);
        assert_eq!((named.len(), named[0].named, named[1].named), (2, true, false));
        // Heard, it is an ordinary one.
        r.record(reception(0x8B, 30)).unwrap();
        assert_eq!(r.published(&any, 40).len(), 2);
        assert!(r.forget(radio(0x8B)));
        assert_eq!(r.published(&any, 40).len(), 1);
        for id in 0..=255 {
            r.remember(radio(id));
        }
        assert!(r.published(&any, 40).len() <= 2 * MAX_SENSORS);
    }

    #[test]
    fn a_busy_band_does_not_push_out_wired_sensors() {
        let mut r = Registry::default();
        r.record_wired(WIRED, 4, 2100, 0, None);
        for id in 0..=255 {
            r.record(reception(id, 1)).unwrap();
        }
        assert_eq!(r.published(&listed(&[], false), 2)[0].id, WIRED);
    }

    /// Its ID changes when the batteries are replaced.
    #[test]
    fn a_sensor_listed_by_channel_keeps_its_place() {
        let named = |id: &str, name: &str| NamedSensor {
            id: id.parse().unwrap(),
            name: name.into(),
            humidity: false,
        };
        let mut s = listed(&[], false);
        s.sensors = vec![named("prologue-1-XX", "Balcony"), named("prologue-2-XX", "Sauna")];
        let mut r = Registry::default();
        let show = |r: &Registry, s: &Settings, now| -> Vec<_> {
            let list = r.published(s, now);
            list.iter()
                .map(|p| (p.name.clone(), p.id.to_string(), p.online, p.age_s))
                .collect()
        };
        for (sent, at) in [(0x96, 10), (0x69, 1000)] {
            r.record(prologue(sent, at)).unwrap();
            for accept_any in [false, true] {
                s.accept_any = accept_any;
                assert_eq!(
                    show(&r, &s, at + 5),
                    [
                        ("Balcony".into(), "prologue-1-XX".into(), true, Some(5)),
                        ("Sauna".into(), "prologue-2-XX".into(), false, None)
                    ]
                );
            }
        }
        let heard = &parse(&r.heard_json(&s, 0, 1005))["heard"][0];
        assert_eq!(heard["listed"], true);
        assert_eq!(heard["reading"]["id"], "prologue-1-69");
        assert_eq!(heard["reading"]["any_id"], "prologue-1-XX");
        // Listed by itself, the later one leaves the channel to the other.
        s.sensors.push(named("prologue-1-69", "Garage"));
        let ages: Vec<_> = show(&r, &s, 1005).into_iter().map(|p| (p.0, p.3)).collect();
        assert_eq!(
            ages,
            [
                ("Balcony".into(), Some(995)),
                ("Sauna".into(), None),
                ("Garage".into(), Some(5))
            ]
        );
    }

    /// Received from two MTX 86-01355 sensors, one of them before and after its batteries were taken out.
    #[test]
    fn whichever_rubicson_is_not_listed() {
        let named = |id: &str| NamedSensor {
            id: id.parse().unwrap(),
            name: id.into(),
            humidity: false,
        };
        let mut s = listed(&[], false);
        s.sensors = vec![named("rubicson-0A"), named("rubicson-XX")];
        let mut r = Registry::default();
        for (value, at_s) in [
            (0x9B80EBFF0, 10),
            (0x0A8106FD2, 22),
            (0x1480FEF96, 500),
            (0x0A8105FFF, 530),
        ] {
            r.record(Reception {
                at_s,
                utc: None,
                bits: Bits {
                    value,
                    len: 36,
                    coding: Coding::ShortGaps,
                },
                repeats: 4,
                copies: 5,
                dbm: -60,
            })
            .unwrap();
        }
        let temps: Vec<_> = r
            .published(&s, 540)
            .iter()
            .map(|p| p.sensor.unwrap().measured.temp_x100)
            .collect();
        assert_eq!(temps, [2610, 2540]);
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
        let pieces = r.heard_json(&s, 0, 60);
        assert!(pieces.iter().all(|p| p.len() < 600), "each needs a block of memory");
        let all = parse(&pieces);
        assert_eq!(all["heard"].as_array().unwrap().len(), MAX_HEARD);
        assert_eq!(all["heard"][0]["reading"]["temperature"], -11.6);
        assert_eq!(all["heard"][0]["listed"], true);
        assert_eq!(all["heard"][0]["name"], s.sensors[0].name.as_str());
        assert_eq!(all["heard"][1]["rejected"], "only 2 matching repeats");
        assert_eq!(all["heard"][1]["name"], Value::Null);
        assert_eq!(all["heard"][0]["heard_at"], json!(reception(0x8B, 50).utc.map(rfc3339)));
        assert_eq!(parse(&r.heard_json(&s, 49, 60))["heard"].as_array().unwrap().len(), 2);
        assert_eq!(parse(&r.heard_json(&s, 99, 60)), json!({"seq": 51, "heard": []}));
        assert_eq!(
            parse(&sensors_json(&r.published(&s, 60)))["sensors"][0]["id"],
            "auriol-8B"
        );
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

    /// From a Clas Ohlson 36-9236 at 24.1 degrees, with this last byte.
    fn nexus(last: u8, at_s: u64) -> Reception {
        let value = 0x2C80F1F00 | u128::from(last);
        Reception {
            bits: Bits {
                value,
                len: 36,
                ..Bits::default()
            },
            ..reception(0, at_s)
        }
    }

    #[test]
    fn a_known_sensor_tells_nexus_from_rubicson() {
        let id = |r: Result<Reading, Reject>| r.map(|r| (r.sensor().to_string(), r.humidity));
        // At 24.1 degrees, this humidity is the check byte of a Rubicson.
        let both = 91;
        let mut registry = Registry::default();
        assert_eq!(id(registry.record(nexus(29, 0))), Ok(("nexus-1-2C".into(), Some(29))));
        assert_eq!(
            id(registry.record(nexus(both, 57))),
            Ok(("nexus-1-2C".into(), Some(both)))
        );
        assert_eq!(id(registry.record(nexus(both, 5000))), Ok(("rubicson-2C".into(), None)));
        // Now a Rubicson is known, so another byte is damage.
        assert_eq!(id(registry.record(nexus(29, 5057))), Err(Reject::Checksum));
        // Without humidity, and no humidity at all.
        let mut registry = Registry::default();
        assert_eq!(id(registry.record(nexus(0, 0))), Ok(("nexus-1-2C".into(), None)));
        assert_eq!(id(registry.record(nexus(101, 0))), Err(Reject::Checksum));
    }

    /// As received from a Clas Ohlson 36-6726.
    pub fn bresser(at_s: u64) -> Reception {
        Reception {
            bits: Bits {
                value: 0x1C02D303F5A,
                len: 41,
                coding: Coding::Pulses,
            },
            ..reception(0, at_s)
        }
    }

    #[test]
    fn a_known_sensor_tells_bresser_from_gtwt03() {
        let bresser = |value: u128, at_s: u64| {
            let mut r = bresser(at_s);
            r.bits.value = value;
            r
        };
        let id = |r: Result<Reading, Reject>| r.map(|r| (r.sensor().to_string(), r.temp_x10));
        // Right check bytes for both. As a GT-WT-03 the second one would be at 131.2 degrees.
        let (both, not_both) = (0x1C02C624896, 0x1C02C6A4096);
        let mut registry = Registry::default();
        assert_eq!(
            id(registry.record(bresser(not_both, 0))),
            Ok(("bresser-1-E0".into(), 205))
        );
        assert_eq!(
            id(registry.record(bresser(both, 114))),
            Ok(("bresser-1-E0".into(), 203))
        );
        assert_eq!(
            id(registry.record(bresser(both, 5000))),
            Ok(("gtwt03-4-E0".into(), 292))
        );
        // Now that one is known.
        assert_eq!(
            id(registry.record(bresser(not_both, 5057))),
            Ok(("bresser-1-E0".into(), 205))
        );
        assert_eq!(
            id(registry.record(bresser(both, 5114))),
            Ok(("gtwt03-4-E0".into(), 292))
        );
    }

    #[test]
    fn a_bressers_humidity_needs_the_setting() {
        let mut r = Registry::default();
        r.record(bresser(10)).unwrap();
        let mut s = Settings::default();
        let shown = |s: &Settings| {
            let p = r.published(s, 20).remove(0);
            let heard = parse(&r.heard_json(s, 0, 20))["heard"][0]["reading"].clone();
            (
                p.humidity,
                p.json()["humidity"].clone(),
                heard["humidity"].clone(),
                heard["humidity_unverified"].clone(),
            )
        };
        let (none, right) = (Value::Null, json!(31));
        let hidden = (false, none.clone(), none.clone(), right.clone());
        assert_eq!(shown(&s), hidden);
        for id in ["bresser-1-E0", "bresser-1-XX"] {
            s.sensors = serde_json::from_value(json!([{"id": id, "name": "Cellar"}])).unwrap();
            assert_eq!(shown(&s), hidden);
            s.sensors[0].humidity = true;
            assert_eq!(shown(&s), (true, right.clone(), right.clone(), none.clone()));
        }
    }

    /// As received from a Clas Ohlson 36-6726. Those with a wrong humidity cannot be on this channel.
    #[test]
    fn a_bressers_humidity_is_right_on_channel_2() {
        let mut r = Registry::default();
        let mut sent = bresser(10);
        sent.bits.value = 0x0AE4D56A0F0;
        r.record(sent).unwrap();
        let mut s = Settings::default();
        for sensors in [
            json!([]),
            json!([{"id": "bresser-2-57", "name": "Cellar"}]),
            json!([{"id": "bresser-2-XX", "name": "Cellar"}]),
        ] {
            s.sensors = serde_json::from_value(sensors).unwrap();
            let p = r.published(&s, 20).remove(0);
            assert!(p.humidity);
            assert_eq!(p.json()["humidity"], 80);
            let heard = &parse(&r.heard_json(&s, 0, 20))["heard"][0]["reading"];
            assert_eq!(
                (&heard["humidity"], &heard["humidity_unverified"]),
                (&json!(80), &Value::Null)
            );
        }
    }

    /// Received from a Clas Ohlson 36-6720 at 24.0 and 24.5 C.
    #[test]
    fn a_bresser_is_one_sensor() {
        let gaps = |value, len, at_s| Reception {
            bits: Bits {
                value,
                len,
                ..Bits::default()
            },
            ..reception(0, at_s)
        };
        let own = |value, at_s| Reception {
            bits: Bits {
                value,
                len: 41,
                coding: Coding::Pulses,
            },
            ..reception(0, at_s)
        };
        let mut registry = Registry::default();
        assert!(
            registry
                .record(gaps(0xB_580F_0F0E, 36, 0))
                .is_ok_and(|r| r.model == Model::Nexus)
        );
        assert!(
            registry
                .record(own(0x16A_2CE8_1C9A, 1))
                .is_ok_and(|r| r.model == Model::Bresser)
        );
        assert_eq!((registry.radio.len(), registry.heard.len()), (1, 1));

        assert_eq!(registry.record(gaps(0xB_580F_5F0E_0000, 52, 60)), Err(Reject::Twin));
        assert_eq!(registry.heard.len(), 2, "its own packet has not arrived yet");
        registry.record(own(0x16A_2CFA_1CAC, 61)).unwrap();
        assert_eq!((registry.radio.len(), registry.heard.len()), (1, 2));

        // Its own packet is missed, or has another temperature: the first one stays.
        assert_eq!(registry.record(gaps(0xB_580F_0F0E_0000, 52, 120)), Err(Reject::Twin));
        registry.record(own(0x16A_2CFA_1CAC, 121)).unwrap();
        assert_eq!(registry.heard.len(), 4);

        // One with another ID, and one that is not a Nexus and zeros.
        assert_eq!(
            registry.record(gaps(0x4_780F_7F0D_0000, 52, 122)),
            Err(Reject::Length(52))
        );
        assert_eq!(
            registry.record(gaps(0xB_580F_5F0E_0001, 52, 122)),
            Err(Reject::Length(52))
        );
    }
}
