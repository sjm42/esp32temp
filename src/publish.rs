//! MQTT topics and payloads, with Home Assistant discovery.

use serde_json::{Value, json};

use crate::{
    registry::{Link, Published, measurement_json},
    rfc3339,
    sensor::SensorId,
};

const DISCOVERY_PREFIX: &str = "homeassistant";

pub struct Message {
    pub topic: String,
    /// Empty removes a retained message.
    pub payload: String,
}

pub struct Topics<'a> {
    pub root: &'a str,
    /// Unique per board.
    pub device: &'a str,
}

/// component, key, name, device class, unit, state class, diagnostic
type Entity = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    bool,
);

const ENTITIES: [Entity; 5] = [
    (
        "sensor",
        "temperature",
        "Temperature",
        "temperature",
        "°C",
        "measurement",
        false,
    ),
    ("sensor", "humidity", "Humidity", "humidity", "%", "measurement", false),
    ("binary_sensor", "battery_low", "Battery", "battery", "", "", true),
    (
        "sensor",
        "rssi_dbm",
        "Signal",
        "signal_strength",
        "dBm",
        "measurement",
        true,
    ),
    ("sensor", "last_heard", "Last heard", "timestamp", "", "", true),
];

/// What decides which entities a sensor has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kind {
    pub id: SensorId,
    pub humidity: bool,
}

impl From<&Published> for Kind {
    fn from(p: &Published) -> Self {
        Self {
            id: p.id,
            humidity: p.humidity,
        }
    }
}

/// The wired ones send nothing but the temperature.
fn entities(kind: Kind) -> impl Iterator<Item = &'static Entity> {
    ENTITIES.iter().filter(move |e| match e.1 {
        "temperature" | "last_heard" => true,
        "humidity" => kind.humidity,
        _ => !kind.id.wired(),
    })
}

impl Topics<'_> {
    /// Whether this board is connected. Also the last will.
    pub fn status(&self) -> String {
        format!("{}/status", self.root)
    }

    pub fn uptime(&self) -> String {
        format!("{}/uptime", self.root)
    }

    /// The same topic for unnamed wired sensors as in versions 1 and 2.
    pub fn state(&self, key: &str) -> String {
        format!("{}/{key}", self.root)
    }

    pub fn availability(&self, key: &str) -> String {
        format!("{}/{key}/availability", self.root)
    }

    /// All of the topics `availability` returns.
    pub fn all_availability(&self) -> String {
        self.availability("+")
    }

    /// The sensor without a name that a topic of `availability` is for.
    pub fn unnamed(&self, topic: &str) -> Option<SensorId> {
        let key = topic
            .strip_prefix(self.root)?
            .strip_prefix('/')?
            .strip_suffix("/availability")?;
        key.parse().ok().filter(|id: &SensorId| id.to_string() == key)
    }

    fn unique(&self, key: &str) -> String {
        format!("esp32temp_{}_{key}", self.device)
    }

    fn discovery(&self, component: &str, key: &str, field: &str) -> String {
        format!("{DISCOVERY_PREFIX}/{component}/{}/{field}/config", self.unique(key))
    }

    /// All messages for a sensor, to be sent retained when they change.
    pub fn messages(&self, sensor: &Published, discovery: bool) -> Vec<Message> {
        let key = &sensor.key;
        let mut out = Vec::new();
        if discovery {
            out.extend(entities(sensor.into()).map(|entity| Message {
                topic: self.discovery(entity.0, key, entity.1),
                payload: self.discovery_config(sensor, entity).to_string(),
            }));
        }
        if let Some(s) = &sensor.sensor {
            let mut state = measurement_json(&s.measured);
            if let Link::Radio { dbm, .. } = s.link {
                state["rssi_dbm"] = dbm.into();
            }
            state["last_heard"] = s.utc.map(rfc3339).into();
            out.push(Message {
                topic: self.state(key),
                payload: state.to_string(),
            });
        }
        out.push(Message {
            topic: self.availability(key),
            payload: if sensor.online { "online" } else { "offline" }.into(),
        });
        out
    }

    /// Removes what is retained for a sensor, but not what `successor`, now known by the same key, sends too.
    pub fn removal(&self, key: &str, kind: Kind, successor: Option<Kind>) -> Vec<Message> {
        let kept = |e: &Entity| successor.is_some_and(|new| entities(new).any(|other| other.1 == e.1));
        let mut topics: Vec<_> = entities(kind)
            .filter(|e| !kept(e))
            .map(|e| self.discovery(e.0, key, e.1))
            .collect();
        if successor.is_none() {
            topics.extend([self.state(key), self.availability(key)]);
        }
        let empty = |topic| Message {
            topic,
            payload: String::new(),
        };
        topics.into_iter().map(empty).collect()
    }

    fn discovery_config(&self, sensor: &Published, entity: &Entity) -> Value {
        let (component, field, name, class, unit, state_class, diagnostic) = *entity;
        let unique = self.unique(&sensor.key);
        let (manufacturer, model) = sensor.id.product();
        let mut config = json!({
            "name": name,
            "unique_id": format!("{unique}_{field}"),
            "device_class": class,
            "state_topic": self.state(&sensor.key),
            "value_template": if component == "binary_sensor" {
                format!("{{{{ 'ON' if value_json.{field} else 'OFF' }}}}")
            } else {
                format!("{{{{ value_json.{field} }}}}")
            },
            "device": {
                "identifiers": [unique],
                "name": sensor.name,
                "manufacturer": manufacturer,
                "model": model,
            },
            "origin": { "name": "esp32temp", "sw_version": env!("CARGO_PKG_VERSION") },
        });
        // The time last heard stays of interest once the sensor is silent.
        let mut availability = vec![json!({ "topic": self.status() })];
        if field != "last_heard" {
            availability.push(json!({ "topic": self.availability(&sensor.key) }));
        }
        config["availability"] = availability.into();
        config["availability_mode"] = "all".into();
        for (name, value) in [("unit_of_measurement", unit), ("state_class", state_class)] {
            if !value.is_empty() {
                config[name] = value.into();
            }
        }
        if diagnostic {
            config["entity_category"] = "diagnostic".into();
        }
        config
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{
        registry::{
            Registry,
            tests::{WIRED, bresser, radio, reception, rubicson},
        },
        settings::Settings,
    };

    const TOPICS: Topics = Topics {
        root: "esp32temp",
        device: "47b504",
    };

    fn kind(id: SensorId) -> Kind {
        Kind {
            id,
            humidity: id.has_humidity(),
        }
    }

    fn heard() -> Published {
        let mut r = Registry::default();
        r.record(reception(0x8B, 10)).unwrap();
        r.published(&Settings::default(), 20).remove(0)
    }

    #[test]
    fn tells_unnamed_sensors_by_their_topics() {
        assert_eq!(TOPICS.all_availability(), "esp32temp/+/availability");
        for id in [radio(0x8B), WIRED] {
            assert_eq!(TOPICS.unnamed(&TOPICS.availability(&id.to_string())), Some(id));
        }
        for other in [
            "esp32temp/freezer/availability",
            "esp32temp/auriol-8b/availability",
            "esp32temp/auriol-8B",
            "esp32temp-dev/auriol-8B/availability",
            "esp32temp/status",
        ] {
            assert_eq!(TOPICS.unnamed(other), None, "{other}");
        }
    }

    #[test]
    fn state_and_availability() {
        let messages = TOPICS.messages(&heard(), false);
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].topic, "esp32temp/auriol-8B");
        let state: Value = serde_json::from_str(&messages[0].payload).unwrap();
        assert_eq!(
            state,
            json!({"temperature": -11.6, "humidity": 33, "battery_low": false, "channel": 1, "rssi_dbm": -72,
                   "last_heard": "2026-12-24T23:59:59Z"})
        );
        assert_eq!(
            (messages[1].topic.as_str(), messages[1].payload.as_str()),
            ("esp32temp/auriol-8B/availability", "online")
        );
    }

    #[test]
    fn an_unheard_sensor_has_no_state() {
        let silent = Published {
            sensor: None,
            online: false,
            age_s: None,
            ..heard()
        };
        let messages = TOPICS.messages(&silent, false);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].payload, "offline");
    }

    #[test]
    fn discovery_names_existing_topics() {
        let messages = TOPICS.messages(&heard(), true);
        assert_eq!(messages.len(), 7);
        let config: Value = serde_json::from_str(&messages[0].payload).unwrap();
        assert_eq!(
            messages[0].topic,
            "homeassistant/sensor/esp32temp_47b504_auriol-8B/temperature/config"
        );
        assert_eq!(config["state_topic"], "esp32temp/auriol-8B");
        assert_eq!(config["value_template"], "{{ value_json.temperature }}");
        assert_eq!(config["availability"][1]["topic"], "esp32temp/auriol-8B/availability");
        let battery: Value = serde_json::from_str(&messages[2].payload).unwrap();
        assert_eq!(
            battery["value_template"],
            "{{ 'ON' if value_json.battery_low else 'OFF' }}"
        );
    }

    /// The topic and the payload's field are those of versions 1 and 2.
    #[test]
    fn wired_sensors_have_only_a_temperature() {
        let mut r = Registry::default();
        r.record_wired(WIRED, 4, 2106, 10, None);
        let messages = TOPICS.messages(&r.published(&Settings::default(), 20)[0], true);
        assert_eq!(messages.len(), 4);
        assert_eq!(messages[2].topic, "esp32temp/281CB801000000A2");
        let state: Value = serde_json::from_str(&messages[2].payload).unwrap();
        assert_eq!(state, json!({"temperature": 21.06, "last_heard": null}));
        let config: Value = serde_json::from_str(&messages[0].payload).unwrap();
        assert_eq!(config["device"]["model"], "DS18B20");
        assert_eq!(TOPICS.removal("boiler", kind(WIRED), None).len(), 4);
    }

    #[test]
    fn a_rubicson_has_no_humidity() {
        let mut r = Registry::default();
        r.record(rubicson(10)).unwrap();
        let messages = TOPICS.messages(&r.published(&Settings::default(), 20)[0], true);
        assert_eq!(messages.len(), 6);
        assert!(messages.iter().all(|m| !m.topic.contains("humidity")));
        assert_eq!(messages[4].topic, "esp32temp/rubicson-FB");
        let state: Value = serde_json::from_str(&messages[4].payload).unwrap();
        assert_eq!(
            state,
            json!({"temperature": 25.7, "battery_low": false, "channel": 1, "rssi_dbm": -72,
                   "last_heard": "2026-12-24T23:59:59Z"})
        );
        let topics: Vec<_> = messages.into_iter().map(|m| m.topic).collect();
        let removed = TOPICS.removal("rubicson-FB", kind("rubicson-FB".parse().unwrap()), None);
        assert!(removed.iter().map(|m| &m.topic).eq(&topics));
    }

    #[test]
    fn removal_covers_every_message() {
        let mut sent: Vec<_> = TOPICS.messages(&heard(), true).into_iter().map(|m| m.topic).collect();
        let mut removed: Vec<_> = TOPICS
            .removal("auriol-8B", kind(radio(0x8B)), None)
            .into_iter()
            .map(|m| m.topic)
            .collect();
        sent.sort();
        removed.sort();
        assert_eq!(sent, removed);
    }

    /// Batteries, model or protocol may change: the topics and entities belong to the name.
    #[test]
    fn a_replaced_sensor_keeps_its_topics() {
        let mut r = Registry::default();
        r.record(reception(0x8B, 10)).unwrap();
        r.record(rubicson(11)).unwrap();
        let topics = |id: &str| -> Vec<_> {
            let mut s = Settings::default();
            s.sensors = serde_json::from_value(json!([{"id": id, "name": "Jääkaappi"}])).unwrap();
            let messages = TOPICS.messages(&r.published(&s, 20)[0], true);
            messages.into_iter().map(|m| m.topic).collect()
        };
        let (old, new) = (topics("auriol-8B"), topics("rubicson-FB"));
        assert_eq!(new[4], "esp32temp/jaakaappi");
        assert_eq!(
            new[0],
            "homeassistant/sensor/esp32temp_47b504_jaakaappi/temperature/config"
        );
        let rubicson = kind("rubicson-FB".parse().unwrap());
        let removed = TOPICS.removal("jaakaappi", kind(radio(0x8B)), Some(rubicson));
        let removed: Vec<_> = removed.into_iter().map(|m| m.topic).collect();
        assert_eq!(
            removed,
            ["homeassistant/sensor/esp32temp_47b504_jaakaappi/humidity/config"]
        );
        let left: Vec<_> = old.into_iter().filter(|topic| !removed.contains(topic)).collect();
        assert_eq!(left, new);
        assert!(
            TOPICS
                .removal("jaakaappi", rubicson, Some(kind(radio(0x8B))))
                .is_empty()
        );
    }

    #[test]
    fn a_bressers_humidity_comes_and_goes_with_the_setting() {
        let mut r = Registry::default();
        r.record(bresser(10)).unwrap();
        let mut s = Settings::default();
        s.sensors = serde_json::from_value(json!([{"id": "bresser-1-E0", "name": "Cellar"}])).unwrap();
        let without = r.published(&s, 20).remove(0);
        s.sensors[0].humidity = true;
        let with = r.published(&s, 20).remove(0);
        let count = |p| {
            let messages = TOPICS.messages(p, true);
            messages
                .iter()
                .filter(|m| m.topic.contains("humidity") || m.payload.contains("\"humidity\":31"))
                .count()
        };
        assert_eq!((count(&without), count(&with)), (0, 2));
        let removed = TOPICS.removal("cellar", (&with).into(), Some((&without).into()));
        assert_eq!(removed.len(), 1);
        assert_eq!(
            removed[0].topic,
            "homeassistant/sensor/esp32temp_47b504_cellar/humidity/config"
        );
        assert!(
            TOPICS
                .removal("cellar", (&without).into(), Some((&with).into()))
                .is_empty()
        );
    }
}
