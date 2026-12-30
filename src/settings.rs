//! Persistent settings: defaults, validation, partial updates and what the API may show of them.

use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    relay::Relay,
    sensor::SensorId,
    transmit::{MAX_SENDING, check_id},
};

pub const MAX_SENSORS: usize = 24;
/// Larger than any valid settings document, a CA certificate included.
pub const MAX_JSON: usize = 8192;
const MAX_CA: usize = 4000;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub hostname: String,
    /// Empty: the public NTP pool.
    pub ntp: String,
    /// SHA-256 of the admin token in hex. Empty: none set.
    pub(crate) admin_token: String,
    pub wifi: Wifi,
    pub mqtt: Mqtt,
    pub esphome: bool,
    /// A CC1101 is connected. Its pins are then not searched for wired sensors.
    pub radio: bool,
    /// Act as wireless sensors with it instead of receiving them. A field of its own, as older firmware reads `radio` too.
    pub transmit: bool,
    /// Topics whose values it then sends.
    pub relays: Vec<Relay>,
    pub wired: Wired,
    /// Pass on every sensor heard by radio, not only the listed ones. Wired sensors are always passed on.
    pub accept_any: bool,
    pub sensors: Vec<NamedSensor>,
}

/// DS18B20 sensors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wired {
    /// Seconds between readings.
    pub interval_s: u32,
    /// Further attempts when a reading fails.
    pub retries: u32,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wifi {
    pub ssid: String,
    pub password: String,
    /// Not empty: WPA2 Enterprise.
    pub username: String,
    /// Empty: DHCP. Otherwise the three below it are needed too.
    pub address: String,
    pub mask: String,
    pub gateway: String,
    pub dns: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mqtt {
    pub enabled: bool,
    pub uri: String,
    pub username: String,
    pub password: String,
    pub topic: String,
    /// PEM. Empty: the public certificate authorities.
    pub ca: String,
    /// Whether the broker has to prove its identity with a certificate. Without this anyone in between can pose as it.
    pub verify: bool,
    /// Home Assistant discovery.
    pub discovery: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedSensor {
    pub id: SensorId,
    pub name: String,
    /// Its humidity is right. Only of use for the kinds that may send a wrong one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub humidity: bool,
}

/// What a name may not become: the device's own topics, and `wifi_signal` in ESPHome.
const RESERVED: [&str; 3] = ["status", "uptime", "wifi"];

impl NamedSensor {
    /// The name as part of MQTT topics and of the IDs in Home Assistant, such as `jaakaappi` for Jääkaappi. None if nothing
    /// is left of it.
    pub fn key(&self) -> Option<String> {
        let mut key = String::new();
        for c in self.name.chars().flat_map(char::to_lowercase) {
            match c {
                'a'..='z' | '0'..='9' => key.push(c),
                'à'..='å' => key.push('a'),
                'è'..='ë' => key.push('e'),
                'ì'..='ï' => key.push('i'),
                'ò'..='ö' | 'ø' => key.push('o'),
                'ù'..='ü' => key.push('u'),
                'æ' => key.push_str("ae"),
                'ß' => key.push_str("ss"),
                'ç' => key.push('c'),
                'ñ' => key.push('n'),
                // An accent written as a character of its own.
                '\u{300}'..='\u{36F}' => {}
                _ if key.is_empty() || key.ends_with('_') => {}
                _ => key.push('_'),
            }
        }
        key.truncate(key.trim_end_matches('_').len());
        (!key.is_empty()).then_some(key)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hostname: String::new(),
            ntp: String::new(),
            admin_token: String::new(),
            wifi: Wifi::default(),
            mqtt: Mqtt::default(),
            esphome: true,
            radio: true,
            transmit: false,
            relays: Vec::new(),
            wired: Wired::default(),
            accept_any: true,
            sensors: Vec::new(),
        }
    }
}

impl Default for Wired {
    fn default() -> Self {
        Self {
            interval_s: 60,
            retries: 5,
        }
    }
}

impl Wired {
    /// Two missed readings, and some time to take them.
    pub fn offline_after_s(&self) -> u64 {
        u64::from(self.interval_s) * 2 + 30
    }
}

impl Default for Mqtt {
    fn default() -> Self {
        Self {
            enabled: false,
            uri: String::new(),
            username: String::new(),
            password: String::new(),
            topic: "esp32temp".into(),
            ca: String::new(),
            verify: true,
            discovery: true,
        }
    }
}

/// A partial update. Absent fields keep their value; an empty string clears one.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Patch {
    hostname: Option<String>,
    ntp: Option<String>,
    admin_token: Option<String>,
    wifi: WifiPatch,
    mqtt: MqttPatch,
    esphome: Option<bool>,
    radio: Option<bool>,
    transmit: Option<bool>,
    relays: Option<Vec<Relay>>,
    wired: WiredPatch,
    accept_any: Option<bool>,
    sensors: Option<Vec<NamedSensor>>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct WiredPatch {
    interval_s: Option<u32>,
    retries: Option<u32>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct WifiPatch {
    ssid: Option<String>,
    password: Option<String>,
    username: Option<String>,
    address: Option<String>,
    mask: Option<String>,
    gateway: Option<String>,
    dns: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct MqttPatch {
    enabled: Option<bool>,
    uri: Option<String>,
    username: Option<String>,
    password: Option<String>,
    topic: Option<String>,
    ca: Option<String>,
    verify: Option<bool>,
    discovery: Option<bool>,
}

fn set<T>(target: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *target = value;
    }
}

/// What a change of settings requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effect {
    pub restart: bool,
    pub mqtt: bool,
}

impl Settings {
    /// The settings with a JSON patch applied, or why it is not valid.
    pub fn patched(&self, json: &[u8]) -> Result<Self, String> {
        let p: Patch = serde_json::from_slice(json).map_err(|e| format!("Invalid settings: {e}"))?;
        let mut s = self.clone();
        let other_network = p.wifi.ssid.as_ref().is_some_and(|ssid| *ssid != s.wifi.ssid);
        if other_network && p.wifi.password.is_none() {
            // Never send the password of one network to another.
            s.wifi.password.clear();
        }
        set(&mut s.hostname, p.hostname);
        set(&mut s.ntp, p.ntp);
        set(&mut s.wifi.ssid, p.wifi.ssid);
        set(&mut s.wifi.password, p.wifi.password);
        set(&mut s.wifi.username, p.wifi.username);
        set(&mut s.wifi.address, p.wifi.address);
        set(&mut s.wifi.mask, p.wifi.mask);
        set(&mut s.wifi.gateway, p.wifi.gateway);
        set(&mut s.wifi.dns, p.wifi.dns);
        if p.mqtt
            .uri
            .as_ref()
            .is_some_and(|uri| !broker(uri).eq_ignore_ascii_case(broker(&s.mqtt.uri)))
            && p.mqtt.password.is_none()
        {
            s.mqtt.password.clear();
        }
        set(&mut s.mqtt.enabled, p.mqtt.enabled);
        set(&mut s.mqtt.uri, p.mqtt.uri);
        set(&mut s.mqtt.username, p.mqtt.username);
        set(&mut s.mqtt.password, p.mqtt.password);
        set(&mut s.mqtt.topic, p.mqtt.topic);
        set(&mut s.mqtt.ca, p.mqtt.ca.map(|ca| ca.trim().into()));
        set(&mut s.mqtt.verify, p.mqtt.verify);
        set(&mut s.mqtt.discovery, p.mqtt.discovery);
        set(&mut s.esphome, p.esphome);
        set(&mut s.radio, p.radio);
        set(&mut s.transmit, p.transmit);
        set(&mut s.relays, p.relays);
        set(&mut s.wired.interval_s, p.wired.interval_s);
        set(&mut s.wired.retries, p.wired.retries);
        set(&mut s.accept_any, p.accept_any);
        set(&mut s.sensors, p.sensors);
        if let Some(token) = p.admin_token {
            let printable = token.bytes().all(|b| b.is_ascii_graphic());
            check(
                printable && (8..=128).contains(&token.len()),
                "The admin token must have 8 to 128 printable ASCII characters without spaces",
            )?;
            s.admin_token = digest(&token);
        }
        s.validate()?;
        Ok(s)
    }

    fn validate(&self) -> Result<(), String> {
        let host = self.hostname.as_bytes();
        check(
            host.len() <= 32
                && host.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-')
                && host.first() != Some(&b'-')
                && host.last() != Some(&b'-'),
            "The hostname may have up to 32 letters, digits and hyphens",
        )?;
        check(self.ntp.len() <= 64 && plain(&self.ntp), "Invalid NTP server")?;

        let w = &self.wifi;
        check(w.ssid.len() <= 32, "The network name is longer than 32 bytes")?;
        check(w.username.len() <= 64, "The Wi-Fi username is longer than 64 bytes")?;
        let password = if w.username.is_empty() {
            w.password.is_empty() || (8..=63).contains(&w.password.len())
        } else {
            (1..=64).contains(&w.password.len())
        };
        check(password, "The Wi-Fi password must have 8 to 63 characters")?;
        if !w.address.is_empty() {
            for (value, name) in [
                (&w.address, "address"),
                (&w.mask, "mask"),
                (&w.gateway, "gateway"),
                (&w.dns, "DNS server"),
            ] {
                check(value.parse::<Ipv4Addr>().is_ok(), &format!("Invalid IPv4 {name}"))?;
            }
            check(w.prefix().is_some(), "Invalid IPv4 mask")?;
        }

        let m = &self.mqtt;
        let host = m.uri.strip_prefix("mqtt://").or_else(|| m.uri.strip_prefix("mqtts://"));
        check(
            m.uri.is_empty() && !m.enabled || host.is_some_and(|h| !h.is_empty() && h.len() <= 128 && plain(h)),
            "The broker must be mqtt://host:port or mqtts://host:port",
        )?;
        check(
            m.username.len() <= 128 && m.password.len() <= 128,
            "The MQTT username or password is longer than 128 bytes",
        )?;
        check(topic(&m.topic, 64), "Invalid MQTT topic")?;
        check(
            m.ca.is_empty()
                || m.ca.len() <= MAX_CA
                    && m.ca.starts_with("-----BEGIN CERTIFICATE-----")
                    && m.ca.ends_with("-----END CERTIFICATE-----"),
            "The CA certificate must be PEM of at most 4000 bytes",
        )?;

        check(
            self.relays.len() <= MAX_SENDING,
            &format!("At most {MAX_SENDING} sensors can be sent"),
        )?;
        for (i, r) in self.relays.iter().enumerate() {
            check(topic(&r.topic, 128), "Invalid MQTT topic of a value to send")?;
            check_id(r.id)?;
            check((1..=3).contains(&r.channel), "The channel must be 1 to 3")?;
            check(
                self.relays[..i].iter().all(|other| other.id != r.id),
                &format!("Sensor {} is to be sent twice", r.id),
            )?;
            check(
                (1..=1440).contains(&r.max_age_min),
                "A value can be sent for 1 to 1440 minutes",
            )?;
        }

        check(
            (1..=86_400).contains(&self.wired.interval_s),
            "The interval of wired sensors must be 1 to 86400 seconds",
        )?;
        check(self.wired.retries <= 20, "At most 20 retries are possible")?;
        check(
            self.sensors.len() <= MAX_SENSORS,
            &format!("At most {MAX_SENSORS} sensors can be listed"),
        )?;
        for (i, s) in self.sensors.iter().enumerate() {
            check(
                (1..=32).contains(&s.name.trim().len()) && !s.name.contains(char::is_control),
                "A sensor needs a name of at most 32 bytes",
            )?;
            check(
                self.sensors[..i].iter().all(|other| other.id != s.id),
                &format!("Sensor {} is listed twice", s.id),
            )?;
            if let Some(key) = s.key() {
                check(
                    !RESERVED.contains(&key.as_str()),
                    &format!("A sensor cannot be named {}: the device uses that itself", s.name),
                )?;
                if let Some(other) = self.sensors[..i]
                    .iter()
                    .find(|other| other.key().as_ref() == Some(&key))
                {
                    return Err(format!(
                        "{} and {} would share the MQTT topic {key}. Give each sensor its own name",
                        other.name, s.name
                    ));
                }
            }
        }
        Ok(())
    }

    /// What each listed sensor is called in MQTT and ESPHome: by its name, so that another sensor can take its place. By its ID
    /// if the name cannot be used, as in settings from before names had to be unique.
    pub fn keys(&self) -> Vec<String> {
        let mut keys = Vec::<String>::with_capacity(self.sensors.len());
        for s in &self.sensors {
            let own = s
                .key()
                .filter(|key| !RESERVED.contains(&key.as_str()) && !keys.contains(key));
            keys.push(own.unwrap_or_else(|| s.id.to_string()));
        }
        keys
    }

    pub fn effect(&self, new: &Self) -> Effect {
        Effect {
            restart: self.wifi != new.wifi
                || self.hostname != new.hostname
                || self.ntp != new.ntp
                || self.esphome != new.esphome
                || self.radio != new.radio
                || self.transmit != new.transmit,
            // Topics are subscribed to at the start of a session.
            mqtt: self.mqtt != new.mqtt || self.relays != new.relays,
        }
    }

    pub fn token_set(&self) -> bool {
        !self.admin_token.is_empty()
    }

    pub fn token_valid(&self, token: &str) -> bool {
        self.token_set() && digest(token) == self.admin_token
    }

    /// The passwords, for an administrator who asks to see them. Of the admin token only a hash is known.
    pub fn secrets(&self) -> Value {
        json!({
            "wifi": { "password": self.wifi.password },
            "mqtt": { "password": self.mqtt.password },
        })
    }

    /// For the API: everything but secrets.
    pub fn redacted(&self) -> Value {
        let (w, m) = (&self.wifi, &self.mqtt);
        json!({
            "hostname": self.hostname,
            "ntp": self.ntp,
            "admin_token_set": self.token_set(),
            "wifi": {
                "ssid": w.ssid, "password_set": !w.password.is_empty(), "username": w.username,
                "address": w.address, "mask": w.mask, "gateway": w.gateway, "dns": w.dns,
            },
            "mqtt": {
                "enabled": m.enabled, "uri": m.uri, "username": m.username, "password_set": !m.password.is_empty(),
                "topic": m.topic, "ca": m.ca, "verify": m.verify, "discovery": m.discovery,
            },
            "esphome": self.esphome,
            "radio": self.radio,
            "transmit": self.transmit,
            "relays": self.relays,
            "wired": self.wired,
            "accept_any": self.accept_any,
            "sensors": self.sensors,
        })
    }
}

impl Wifi {
    /// Prefix length of the mask, if it is contiguous.
    pub fn prefix(&self) -> Option<u8> {
        let mask = u32::from(self.mask.parse::<Ipv4Addr>().ok()?);
        (mask.leading_ones() + mask.trailing_zeros() == 32).then_some(mask.leading_ones() as u8)
    }
}

impl Mqtt {
    pub fn tls(&self) -> bool {
        self.uri.starts_with("mqtts://")
    }
}

fn check(ok: bool, message: &str) -> Result<(), String> {
    if ok { Ok(()) } else { Err(message.into()) }
}

/// The host in the address of a broker, without the port.
fn broker(uri: &str) -> &str {
    let host = uri.split_once("://").map_or(uri, |(_, rest)| rest);
    match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    }
}

/// A topic to publish to, or to subscribe to without wildcards.
fn topic(text: &str, max: usize) -> bool {
    (1..=max).contains(&text.len())
        && plain(text)
        && !text.contains(['+', '#', '$'])
        && text.split('/').all(|level| !level.is_empty())
}

fn plain(text: &str) -> bool {
    !text.contains(|c: char| c.is_control() || c.is_whitespace())
}

fn digest(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::registry::tests::radio;

    fn patch(s: &Settings, json: Value) -> Result<Settings, String> {
        s.patched(json.to_string().as_bytes())
    }

    fn error(json: Value) -> String {
        patch(&Settings::default(), json).err().unwrap()
    }

    #[test]
    fn patches_keep_what_they_do_not_name() {
        let first = patch(
            &Settings::default(),
            json!({"wifi": {"ssid": "home", "password": "secret-word"}, "sensors": [{"id": "auriol-8b", "name": "Freezer"}]}),
        )
        .unwrap();
        let second = patch(&first, json!({"accept_any": false})).unwrap();
        assert!(second.wifi == first.wifi && !second.accept_any);
        assert_eq!(
            second.sensors,
            [NamedSensor {
                id: radio(0x8B),
                name: "Freezer".into(),
                humidity: false,
            }]
        );
        assert_eq!(
            first.effect(&second),
            Effect {
                restart: false,
                mqtt: false
            }
        );
    }

    #[test]
    fn stored_form_survives_and_tolerates_missing_fields() {
        let s = patch(
            &Settings::default(),
            json!({"admin_token": "0123456789abcdef", "hostname": "kitchen"}),
        )
        .unwrap();
        let stored = serde_json::to_vec(&s).unwrap();
        assert!(serde_json::from_slice::<Settings>(&stored).unwrap() == s);
        assert!(serde_json::from_slice::<Settings>(b"{}").unwrap() == Settings::default());
    }

    #[test]
    fn secrets_are_shown_only_when_asked_for_and_never_moved() {
        let s = patch(
            &Settings::default(),
            json!({
                "admin_token": "0123456789abcdef",
                "wifi": {"ssid": "home", "password": "wifi-secret"},
                "mqtt": {"uri": "mqtts://broker:8883", "username": "me", "password": "mqtt-secret"},
            }),
        )
        .unwrap();
        let shown = s.redacted().to_string();
        for secret in ["wifi-secret", "mqtt-secret", "0123456789abcdef", &s.admin_token] {
            assert!(!shown.contains(secret));
        }
        assert_eq!(
            s.secrets(),
            json!({"wifi": {"password": "wifi-secret"}, "mqtt": {"password": "mqtt-secret"}})
        );
        assert!(s.token_valid("0123456789abcdef") && !s.token_valid("0123456789abcdeg"));
        assert!(!Settings::default().token_valid(""));
        let moved = patch(
            &s,
            json!({"wifi": {"ssid": "other"}, "mqtt": {"uri": "mqtt://elsewhere"}}),
        )
        .unwrap();
        assert!(moved.wifi.password.is_empty() && moved.mqtt.password.is_empty());
    }

    #[test]
    fn the_same_broker_keeps_its_password() {
        let s = patch(
            &Settings::default(),
            json!({"mqtt": {"uri": "mqtt://broker:1883", "password": "mqtt-secret"}}),
        )
        .unwrap();
        for (uri, kept) in [
            ("mqtts://broker:8883", true),
            ("mqtts://Broker", true),
            ("mqtts://broker.example", false),
            ("mqtts://broker@elsewhere", false),
            ("", false),
        ] {
            let new = patch(&s, json!({"mqtt": {"uri": uri}})).unwrap();
            assert_eq!(!new.mqtt.password.is_empty(), kept, "{uri}");
        }
    }

    #[test]
    fn certificates_are_checked_unless_turned_off() {
        let s = Settings::default();
        assert!(s.mqtt.verify);
        // Settings stored before this option existed.
        let old: Settings = serde_json::from_value(json!({"mqtt": {"uri": "mqtts://broker"}})).unwrap();
        assert!(old.mqtt.verify);
        let off = patch(&s, json!({"mqtt": {"verify": false}})).unwrap();
        assert!(!off.mqtt.verify && s.effect(&off).mqtt);
        assert_eq!(off.redacted()["mqtt"]["verify"], false);
        assert!(!patch(&off, json!({"mqtt": {"topic": "x"}})).unwrap().mqtt.verify);
    }

    #[test]
    fn refuses_invalid_values() {
        for (json, part) in [
            (json!({"hostname": "a b"}), "hostname"),
            (json!({"hostname": "-a"}), "hostname"),
            (json!({"wifi": {"ssid": "x", "password": "short"}}), "8 to 63"),
            (
                json!({"wifi": {"address": "10.0.0.2", "mask": "255.0.255.0", "gateway": "10.0.0.1", "dns": "10.0.0.1"}}),
                "mask",
            ),
            (json!({"wifi": {"address": "10.0.0.2"}}), "mask"),
            (json!({"mqtt": {"enabled": true}}), "broker"),
            (json!({"mqtt": {"uri": "http://x"}}), "broker"),
            (json!({"mqtt": {"topic": "a/#"}}), "topic"),
            (json!({"mqtt": {"topic": "a//b"}}), "topic"),
            (json!({"mqtt": {"ca": "nonsense"}}), "PEM"),
            (json!({"sensors": [{"id": "8B", "name": "x"}]}), "like auriol-8B"),
            (json!({"sensors": [{"id": "auriol-8B", "name": " "}]}), "name"),
            (
                json!({"sensors": [{"id": "auriol-8B", "name": "a"}, {"id": "auriol-8b", "name": "b"}]}),
                "twice",
            ),
            (json!({"relays": [{"topic": "a/#", "id": "rubicson-5A"}]}), "topic"),
            (
                json!({"relays": [{"topic": "a", "id": "rubicson-XX"}]}),
                "ID of its own",
            ),
            (
                json!({"relays": [{"topic": "a", "id": "auriol-5A", "channel": 4}]}),
                "1 to 3",
            ),
            (
                json!({"relays": [{"topic": "a", "id": "rubicson-5A", "max_age_min": 0}]}),
                "1440",
            ),
            (
                json!({"relays": [{"topic": "a", "id": "rubicson-5A"}, {"topic": "b", "id": "rubicson-5a"}]}),
                "twice",
            ),
            (json!({"wired": {"interval_s": 0}}), "86400"),
            (json!({"wired": {"retries": 21}}), "20"),
            (json!({"admin_token": "short"}), "8 to 128"),
            (json!({"nonsense": 1}), "unknown field"),
        ] {
            let e = error(json.clone());
            assert!(e.contains(part), "{json}: {e}");
        }
    }

    #[test]
    fn names_become_keys() {
        let key = |name: &str| {
            let id = radio(0x8B);
            NamedSensor {
                id,
                name: name.into(),
                humidity: false,
            }
            .key()
        };
        for (name, expected) in [
            ("Freezer", "freezer"),
            ("Jääkaappi", "jaakaappi"),
            ("Ja\u{308}a\u{308}kaappi", "jaakaappi"),
            ("ÅÄÖ", "aao"),
            (" Kids' room / 2. floor! ", "kids_room_2_floor"),
            ("a/#+$b", "a_b"),
        ] {
            assert_eq!(key(name).as_deref(), Some(expected));
        }
        assert_eq!(key("温度"), None);
    }

    #[test]
    fn names_must_differ_as_keys() {
        let two =
            |a: &str, b: &str| json!({"sensors": [{"id": "auriol-8B", "name": a}, {"id": "auriol-12", "name": b}]});
        assert!(error(two("Jääkaappi", "jaakaappi")).contains("share the MQTT topic jaakaappi"));
        assert!(error(two("Uptime", "Cellar")).contains("cannot be named Uptime"));
        // No letters to make a key of: the IDs are used.
        let s = patch(&Settings::default(), two("温度", "湿度")).unwrap();
        assert_eq!(s.keys(), ["auriol-8B", "auriol-12"]);
        // Stored before names had to be unique.
        let old: Settings = serde_json::from_value(two("Freezer", "Freezer")).unwrap();
        assert_eq!(old.keys(), ["freezer", "auriol-12"]);
        let old: Settings = serde_json::from_value(two("Status", "Cellar")).unwrap();
        assert_eq!(old.keys(), ["auriol-8B", "cellar"]);
    }

    #[test]
    fn knows_what_a_change_requires() {
        let s = Settings::default();
        let effect = |json| s.effect(&patch(&s, json).unwrap());
        assert_eq!(
            effect(json!({"hostname": "x"})),
            Effect {
                restart: true,
                mqtt: false
            }
        );
        assert!(effect(json!({"radio": false})).restart);
        assert!(effect(json!({"transmit": true})).restart);
        assert!(!effect(json!({"wired": {"interval_s": 5}})).restart);
        let relays = effect(json!({"relays": [{"topic": "esp32temp/freezer", "id": "rubicson-5A"}]}));
        assert!(relays.mqtt && !relays.restart);
        assert_eq!(
            effect(json!({"mqtt": {"topic": "x"}})),
            Effect {
                restart: false,
                mqtt: true
            }
        );
    }

    /// The longest valid settings must still fit the buffers.
    #[test]
    fn full_settings_can_be_stored() {
        let mut s = Settings::default();
        s.mqtt.ca = "x".repeat(MAX_CA);
        s.sensors = (0..MAX_SENSORS as u64)
            .map(|rom| NamedSensor {
                id: SensorId::Wired(rom),
                name: "x".repeat(32),
                humidity: true,
            })
            .collect();
        s.relays = (0..MAX_SENDING as u32)
            .map(|id| Relay {
                topic: "x".repeat(128),
                id: SensorId::Radio(crate::sensor::Model::Rubicson, id),
                max_age_min: 1440,
                channel: 3,
            })
            .collect();
        assert!(serde_json::to_vec(&s).unwrap().len() < MAX_JSON - 1000);
    }
}
