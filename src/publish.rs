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

/// What a kind of sensor has. The wired ones send nothing but the temperature.
fn entities(id: SensorId) -> impl Iterator<Item = &'static Entity> {
    ENTITIES.iter().filter(move |e| match e.1 {
        "temperature" | "last_heard" => true,
        "humidity" => id.has_humidity(),
        _ => !id.wired(),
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

    /// The same topic for wired sensors as in versions 1 and 2.
    pub fn state(&self, id: SensorId) -> String {
        format!("{}/{id}", self.root)
    }

    pub fn availability(&self, id: SensorId) -> String {
        format!("{}/{id}/availability", self.root)
    }

    fn unique(&self, id: SensorId) -> String {
        format!("esp32temp_{}_{id}", self.device)
    }

    fn discovery(&self, component: &str, id: SensorId, key: &str) -> String {
        format!("{DISCOVERY_PREFIX}/{component}/{}/{key}/config", self.unique(id))
    }

    /// All messages for a sensor, to be sent retained when they change.
    pub fn messages(&self, sensor: &Published, discovery: bool) -> Vec<Message> {
        let id = sensor.id;
        let mut out = Vec::new();
        if discovery {
            out.extend(entities(id).map(|entity| Message {
                topic: self.discovery(entity.0, id, entity.1),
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
                topic: self.state(id),
                payload: state.to_string(),
            });
        }
        out.push(Message {
            topic: self.availability(id),
            payload: if sensor.online { "online" } else { "offline" }.into(),
        });
        out
    }

    /// Removes everything retained for a sensor.
    pub fn removal(&self, id: SensorId) -> Vec<Message> {
        let discovery = entities(id).map(|e| self.discovery(e.0, id, e.1));
        discovery
            .chain([self.state(id), self.availability(id)])
            .map(|topic| Message {
                topic,
                payload: String::new(),
            })
            .collect()
    }

    fn discovery_config(&self, sensor: &Published, entity: &Entity) -> Value {
        let (component, key, name, class, unit, state_class, diagnostic) = *entity;
        let unique = self.unique(sensor.id);
        let (manufacturer, model) = sensor.id.product();
        let mut config = json!({
            "name": name,
            "unique_id": format!("{unique}_{key}"),
            "device_class": class,
            "state_topic": self.state(sensor.id),
            "value_template": if component == "binary_sensor" {
                format!("{{{{ 'ON' if value_json.{key} else 'OFF' }}}}")
            } else {
                format!("{{{{ value_json.{key} }}}}")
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
        if key != "last_heard" {
            availability.push(json!({ "topic": self.availability(sensor.id) }));
        }
        config["availability"] = availability.into();
        config["availability_mode"] = "all".into();
        for (field, value) in [("unit_of_measurement", unit), ("state_class", state_class)] {
            if !value.is_empty() {
                config[field] = value.into();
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
            tests::{WIRED, radio, reception, rubicson},
        },
        settings::Settings,
    };

    const TOPICS: Topics = Topics {
        root: "esp32temp",
        device: "47b504",
    };

    fn heard() -> Published {
        let mut r = Registry::default();
        r.record(reception(0x8B, 10)).unwrap();
        r.published(&Settings::default(), 20).remove(0)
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
        assert_eq!(TOPICS.removal(WIRED).len(), 4);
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
        let removed = TOPICS.removal("rubicson-FB".parse().unwrap());
        assert!(removed.iter().map(|m| &m.topic).eq(&topics));
    }

    #[test]
    fn removal_covers_every_message() {
        let mut sent: Vec<_> = TOPICS.messages(&heard(), true).into_iter().map(|m| m.topic).collect();
        let mut removed: Vec<_> = TOPICS.removal(radio(0x8B)).into_iter().map(|m| m.topic).collect();
        sent.sort();
        removed.sort();
        assert_eq!(sent, removed);
    }
}
