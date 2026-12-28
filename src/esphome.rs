//! ESPHome native API, plaintext, as a pure state machine: bytes in, bytes out.
//!
//! Message numbers and fields are from ESPHome's api.proto.

use std::collections::BTreeMap;

use crate::registry::{Link, Published};

const MAX_PAYLOAD: usize = 8 * 1024;

const HELLO: u32 = 1;
const HELLO_REPLY: u32 = 2;
const DISCONNECT: u32 = 5;
const DISCONNECT_REPLY: u32 = 6;
const PING: u32 = 7;
const PING_REPLY: u32 = 8;
const DEVICE_INFO: u32 = 9;
const DEVICE_INFO_REPLY: u32 = 10;
const LIST: u32 = 11;
const LIST_BINARY_SENSOR: u32 = 12;
const LIST_SENSOR: u32 = 16;
const LIST_DONE: u32 = 19;
const SUBSCRIBE: u32 = 20;
const BINARY_SENSOR_STATE: u32 = 21;
const SENSOR_STATE: u32 = 25;
const SET_NOISE_KEY: u32 = 124;
const SET_NOISE_KEY_REPLY: u32 = 125;

/// What the API shows of the device at one moment.
pub struct View {
    pub name: String,
    pub friendly_name: String,
    pub mac: String,
    pub uptime_s: u64,
    pub wifi_dbm: Option<i32>,
    /// The chip.
    pub model: &'static str,
    pub sensors: Vec<Published>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Missing,
    Number(f32),
    On(bool),
}

#[derive(Debug, Clone, PartialEq)]
struct Entity {
    object_id: String,
    name: String,
    class: &'static str,
    /// Unit and decimals of a sensor; None for a binary sensor.
    measures: Option<(&'static str, u32)>,
    diagnostic: bool,
}

impl Entity {
    /// FNV-1a, never 0.
    fn key(&self) -> u32 {
        let hash = self
            .object_id
            .bytes()
            .fold(0x811C_9DC5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
        hash.max(1)
    }

    fn describe(&self, out: &mut Vec<u8>) {
        let mut p = Message::default();
        p.string(1, &self.object_id)
            .fixed32(2, self.key())
            .string(3, &self.name);
        let category = if self.diagnostic { 2 } else { 0 };
        match self.measures {
            Some((unit, decimals)) => {
                p.string(6, unit).varint(7, decimals).string(9, self.class);
                p.varint(10, 1).varint(13, category); // state class: measurement
                p.frame(LIST_SENSOR, out);
            }
            None => {
                p.string(5, self.class).varint(9, category);
                p.frame(LIST_BINARY_SENSOR, out);
            }
        }
    }

    fn state(&self, state: State, out: &mut Vec<u8>) {
        let mut p = Message::default();
        p.fixed32(1, self.key());
        match state {
            State::Missing => p.varint(3, 1),
            State::Number(v) => p.fixed32(2, v.to_bits()),
            State::On(on) => p.varint(2, on.into()),
        };
        let kind = if self.measures.is_some() {
            SENSOR_STATE
        } else {
            BINARY_SENSOR_STATE
        };
        p.frame(kind, out);
    }
}

fn entities(view: &View) -> Vec<(Entity, State)> {
    let mut out = Vec::new();
    for p in &view.sensors {
        let latest = p.sensor.as_ref().filter(|_| p.online);
        let mut add = |object_id: String, name: &str, class, measures, diagnostic, state| {
            let entity = Entity {
                object_id,
                name: format!("{} {name}", p.name),
                class,
                measures,
                diagnostic,
            };
            out.push((entity, state));
        };
        let number = |v: Option<f32>| v.map_or(State::Missing, State::Number);
        let temperature = number(latest.map(|s| s.measured.celsius() as f32));
        // Home Assistant knows an entity by its object ID.
        let id = p.key.to_lowercase().replace('-', "_");
        let object = |suffix: &str| format!("{id}_{suffix}");
        let class = "temperature";
        if p.id.wired() {
            let named = p.key != p.id.to_string();
            add(
                // Unnamed as in versions 1 and 2. With a name, any other sensor can take its place.
                if named {
                    object(class)
                } else {
                    format!("temperature_{id}")
                },
                class,
                class,
                Some(("°C", 2)),
                false,
                temperature,
            );
            continue;
        }
        let humidity = number(latest.and_then(|s| s.measured.humidity).map(f32::from));
        let signal = number(latest.and_then(|s| match s.link {
            Link::Radio { dbm, .. } => Some(f32::from(dbm)),
            Link::Wired { .. } => None,
        }));
        let battery = latest
            .and_then(|s| s.measured.battery_low)
            .map_or(State::Missing, State::On);
        add(object(class), class, class, Some(("°C", 1)), false, temperature);
        if p.id.has_humidity() {
            add(
                object("humidity"),
                "humidity",
                "humidity",
                Some(("%", 0)),
                false,
                humidity,
            );
        }
        add(object("battery"), "battery", "battery", None, true, battery);
        add(
            object("signal"),
            "signal",
            "signal_strength",
            Some(("dBm", 0)),
            true,
            signal,
        );
        add(
            object("connected"),
            "connected",
            "connectivity",
            None,
            true,
            State::On(p.online),
        );
    }
    let device = |id: &str, name: &str, class, unit| Entity {
        object_id: id.into(),
        name: name.into(),
        class,
        measures: Some((unit, 0)),
        diagnostic: true,
    };
    // Whole minutes, so an idle device does not send an update every second.
    let uptime = State::Number((view.uptime_s / 60 * 60) as f32);
    out.push((device("uptime", "Uptime", "duration", "s"), uptime));
    let wifi = view.wifi_dbm.map_or(State::Missing, |dbm| State::Number(dbm as f32));
    out.push((device("wifi_signal", "Wi-Fi signal", "signal_strength", "dBm"), wifi));
    out
}

/// The peer does not speak the plaintext protocol, or sent nonsense.
#[derive(Debug, PartialEq, Eq)]
pub struct Invalid(pub &'static str);

/// One client connection.
#[derive(Default)]
pub struct Session {
    input: Vec<u8>,
    listed: Option<Vec<Entity>>,
    subscribed: bool,
    sent: BTreeMap<u32, State>,
    closing: bool,
}

impl Session {
    /// Processes received bytes and appends the replies.
    pub fn receive(&mut self, bytes: &[u8], view: &View, out: &mut Vec<u8>) -> Result<(), Invalid> {
        self.input.extend_from_slice(bytes);
        while let Some((kind, _payload)) = take_frame(&mut self.input)? {
            self.handle(kind, view, out);
        }
        Ok(())
    }

    /// Appends the states that changed since they were last sent.
    pub fn update(&mut self, view: &View, out: &mut Vec<u8>) {
        let Some(listed) = self.listed.as_ref().filter(|_| self.subscribed) else {
            return;
        };
        let current = entities(view);
        if !current.iter().map(|(e, _)| e).eq(listed) {
            // Clients read the list of entities only once per connection. They reconnect after this.
            Message::default().frame(DISCONNECT, out);
            self.closing = true;
            return;
        }
        for (entity, state) in current {
            if self.sent.insert(entity.key(), state) != Some(state) {
                entity.state(state, out);
            }
        }
    }

    /// Close the connection once the output is sent.
    pub fn closing(&self) -> bool {
        self.closing
    }

    fn handle(&mut self, kind: u32, view: &View, out: &mut Vec<u8>) {
        let mut p = Message::default();
        match kind {
            HELLO => {
                p.varint(1, 1).varint(2, 10); // API version 1.10
                p.string(3, concat!("esp32temp ", env!("CARGO_PKG_VERSION")))
                    .string(4, &view.name);
                p.frame(HELLO_REPLY, out);
            }
            DISCONNECT => {
                p.frame(DISCONNECT_REPLY, out);
                self.closing = true;
            }
            DISCONNECT_REPLY => self.closing = true,
            PING => p.frame(PING_REPLY, out),
            DEVICE_INFO => {
                p.string(2, &view.name)
                    .string(3, &view.mac)
                    .string(4, env!("CARGO_PKG_VERSION"));
                p.string(6, view.model).string(8, "sjm42.esp32temp");
                p.string(9, env!("CARGO_PKG_VERSION")).varint(10, 80);
                p.string(12, "Espressif").string(13, &view.friendly_name);
                p.frame(DEVICE_INFO_REPLY, out);
            }
            LIST => {
                let listed: Vec<_> = entities(view).into_iter().map(|(entity, _)| entity).collect();
                listed.iter().for_each(|entity| entity.describe(out));
                p.frame(LIST_DONE, out);
                self.listed = Some(listed);
            }
            SUBSCRIBE => {
                self.subscribed = true;
                self.sent.clear();
                self.update(view, out);
            }
            SET_NOISE_KEY => {
                p.varint(1, 0); // not supported
                p.frame(SET_NOISE_KEY_REPLY, out);
            }
            // Requests this device has nothing for, such as logs or Home Assistant states.
            _ => {}
        }
    }
}

/// Removes one complete frame from the start of the buffer.
fn take_frame(input: &mut Vec<u8>) -> Result<Option<(u32, Vec<u8>)>, Invalid> {
    match input.first() {
        None => return Ok(None),
        Some(0) => {}
        Some(1) => {
            return Err(Invalid(
                "the client wants encryption, which this device does not support",
            ));
        }
        Some(_) => return Err(Invalid("not an ESPHome client")),
    }
    let mut at = 1;
    let Some(len) = varint(input, &mut at)? else {
        return Ok(None);
    };
    let Some(kind) = varint(input, &mut at)? else {
        return Ok(None);
    };
    let len = len as usize;
    if len > MAX_PAYLOAD {
        return Err(Invalid("frame too long"));
    }
    if input.len() < at + len {
        return Ok(None);
    }
    let payload = input[at..at + len].to_vec();
    input.drain(..at + len);
    Ok(Some((kind, payload)))
}

/// Up to 32 bits. None if it is not complete yet.
fn varint(data: &[u8], at: &mut usize) -> Result<Option<u32>, Invalid> {
    let mut value = 0_u64;
    for shift in (0..35).step_by(7) {
        let Some(byte) = data.get(*at) else { return Ok(None) };
        *at += 1;
        value |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return u32::try_from(value).map(Some).map_err(|_| Invalid("number too large"));
        }
    }
    Err(Invalid("number too long"))
}

/// A protobuf message being written.
#[derive(Default)]
struct Message(Vec<u8>);

impl Message {
    fn varint(&mut self, field: u32, value: u32) -> &mut Self {
        put_varint(field << 3, &mut self.0);
        put_varint(value, &mut self.0);
        self
    }

    fn fixed32(&mut self, field: u32, value: u32) -> &mut Self {
        put_varint(field << 3 | 5, &mut self.0);
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }

    fn string(&mut self, field: u32, value: &str) -> &mut Self {
        put_varint(field << 3 | 2, &mut self.0);
        put_varint(value.len() as u32, &mut self.0);
        self.0.extend_from_slice(value.as_bytes());
        self
    }

    fn frame(&self, kind: u32, out: &mut Vec<u8>) {
        out.push(0);
        put_varint(self.0.len() as u32, out);
        put_varint(kind, out);
        out.extend_from_slice(&self.0);
    }
}

fn put_varint(mut value: u32, out: &mut Vec<u8>) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{
        registry::{
            OFFLINE_AFTER_S, Registry,
            tests::{WIRED, reception},
        },
        settings::Settings,
    };

    fn view(registry: &Registry, now: u64) -> View {
        View {
            name: "esp32temp-47b504".into(),
            friendly_name: "esp32temp 47b504".into(),
            mac: "48:31:B7:47:B5:04".into(),
            uptime_s: 100,
            wifi_dbm: Some(-60),
            model: "ESP32-C3",
            sensors: registry.published(&Settings::default(), now),
        }
    }

    fn request(kind: u32) -> Vec<u8> {
        let mut out = Vec::new();
        Message::default().frame(kind, &mut out);
        out
    }

    fn kinds(mut out: Vec<u8>) -> Vec<u32> {
        std::iter::from_fn(|| take_frame(&mut out).unwrap().map(|(kind, _)| kind)).collect()
    }

    fn subscribed(v: &View) -> Session {
        let mut session = Session::default();
        let input = [request(HELLO), request(DEVICE_INFO), request(LIST), request(SUBSCRIBE)].concat();
        let mut out = Vec::new();
        // One byte at a time: frames may arrive in any pieces.
        for byte in input {
            session.receive(&[byte], v, &mut out).unwrap();
        }
        let expected = [
            vec![HELLO_REPLY, DEVICE_INFO_REPLY],
            vec![
                LIST_SENSOR,
                LIST_SENSOR,
                LIST_BINARY_SENSOR,
                LIST_SENSOR,
                LIST_BINARY_SENSOR,
            ],
            vec![LIST_SENSOR, LIST_SENSOR, LIST_DONE],
            vec![
                SENSOR_STATE,
                SENSOR_STATE,
                BINARY_SENSOR_STATE,
                SENSOR_STATE,
                BINARY_SENSOR_STATE,
            ],
            vec![SENSOR_STATE, SENSOR_STATE],
        ]
        .concat();
        assert_eq!(kinds(out), expected);
        session
    }

    #[test]
    fn sends_changes_only() {
        let mut r = Registry::default();
        r.record(reception(0x8B, 10)).unwrap();
        let mut session = subscribed(&view(&r, 20));
        let mut out = Vec::new();
        session.update(&view(&r, 30), &mut out);
        assert!(out.is_empty());
        // Offline: four values go missing and the connected state changes.
        session.update(&view(&r, 11 + OFFLINE_AFTER_S), &mut out);
        assert_eq!(kinds(out).len(), 5);
        assert!(!session.closing());
    }

    /// Home Assistant would otherwise start a new history for each sensor.
    #[test]
    fn wired_entities_are_those_of_version_2() {
        let mut r = Registry::default();
        r.record_wired(WIRED, 4, 2106, 10, None);
        let (entity, state) = entities(&view(&r, 20)).remove(0);
        assert_eq!(entity.object_id, "temperature_281cb801000000a2");
        assert_eq!(state, State::Number(21.06));
    }

    #[test]
    fn a_named_sensor_keeps_its_entity_when_replaced() {
        let mut r = Registry::default();
        r.record(reception(0x8B, 10)).unwrap();
        r.record_wired(WIRED, 4, 2106, 10, None);
        for id in [WIRED.to_string().as_str(), "auriol-8B", "rubicson-XX"] {
            let mut v = view(&r, 20);
            let mut s = Settings::default();
            s.sensors = serde_json::from_value(serde_json::json!([{"id": id, "name": "Boiler"}])).unwrap();
            v.sensors = r.published(&s, 20);
            assert_eq!(entities(&v)[0].0.object_id, "boiler_temperature");
        }
    }

    #[test]
    fn a_new_sensor_makes_the_client_reconnect() {
        let mut r = Registry::default();
        r.record(reception(0x8B, 10)).unwrap();
        let mut session = subscribed(&view(&r, 20));
        r.record(reception(0x12, 21)).unwrap();
        let mut out = Vec::new();
        session.update(&view(&r, 22), &mut out);
        assert_eq!(kinds(out), [DISCONNECT]);
        assert!(session.closing());
    }

    #[test]
    fn refuses_other_protocols() {
        let v = view(&Registry::default(), 0);
        for bad in [
            &[1, 0, 0][..],
            b"GET / HTTP/1.1",
            &[0, 0xFF, 0xFF, 0x7F, 1],
            &[0, 0x80, 0x80, 0x80, 0x80, 0x80],
        ] {
            assert!(Session::default().receive(bad, &v, &mut Vec::new()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn encodes_like_protobuf() {
        let mut m = Message::default();
        m.varint(1, 300).string(3, "ab").fixed32(2, 1.0_f32.to_bits());
        let mut out = Vec::new();
        m.frame(SENSOR_STATE, &mut out);
        assert_eq!(
            out,
            [0, 12, 25, 0x08, 0xAC, 0x02, 0x1A, 2, b'a', b'b', 0x15, 0, 0, 0x80, 0x3F]
        );
    }
}
