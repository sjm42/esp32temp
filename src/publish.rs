//! MQTT topics and payloads, with Home Assistant discovery.

use serde_json::{Value, json};

use crate::{
    registry::{Published, celsius},
    rfc3339,
};

const DISCOVERY_PREFIX: &str = "homeassistant";

pub struct Message {
    pub topic: String,
    /// Empty removes a retained message.
    pub payload: String,
}

pub struct Topics<'a> {
    pub root: &'a str,
    /// Unique per receiver.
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

impl Topics<'_> {
    /// Whether this receiver is connected. Also the last will.
    pub fn status(&self) -> String {
        format!("{}/status", self.root)
    }

    pub fn state(&self, id: u8) -> String {
        format!("{}/{id:02X}/state", self.root)
    }

    pub fn availability(&self, id: u8) -> String {
        format!("{}/{id:02X}/availability", self.root)
    }

    fn discovery(&self, component: &str, id: u8, key: &str) -> String {
        format!(
            "{DISCOVERY_PREFIX}/{component}/auriol_{}_{id:02X}/{key}/config",
            self.device
        )
    }

    /// All messages for a sensor, to be sent retained when they change.
    pub fn messages(&self, sensor: &Published, discovery: bool) -> Vec<Message> {
        let id = sensor.id;
        let mut out = Vec::new();
        if discovery {
            out.extend(ENTITIES.iter().map(|entity| Message {
                topic: self.discovery(entity.0, id, entity.1),
                payload: self.discovery_config(sensor, entity).to_string(),
            }));
        }
        if let Some(s) = &sensor.sensor {
            let r = &s.reading;
            let state = json!({
                "temperature": celsius(r),
                "humidity": r.humidity,
                "battery_low": !r.battery_ok,
                "channel": r.channel,
                "rssi_dbm": s.dbm,
                "last_heard": s.utc.map(rfc3339),
            });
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
    pub fn removal(&self, id: u8) -> Vec<Message> {
        let discovery = ENTITIES.iter().map(|e| self.discovery(e.0, id, e.1));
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
        let unique = format!("auriol_{}_{:02X}", self.device, sensor.id);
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
                "manufacturer": "Auriol",
                "model": "4-LD5210",
            },
            "origin": { "name": "esp32auriol", "sw_version": env!("CARGO_PKG_VERSION") },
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
        registry::{Registry, tests::reception},
        settings::Settings,
    };

    const TOPICS: Topics = Topics {
        root: "auriol",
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
        assert_eq!(messages[0].topic, "auriol/8B/state");
        let state: Value = serde_json::from_str(&messages[0].payload).unwrap();
        assert_eq!(
            state,
            json!({"temperature": -11.6, "humidity": 33, "battery_low": false, "channel": 1, "rssi_dbm": -72,
                   "last_heard": "2026-12-24T23:59:59Z"})
        );
        assert_eq!(
            (messages[1].topic.as_str(), messages[1].payload.as_str()),
            ("auriol/8B/availability", "online")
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
            "homeassistant/sensor/auriol_47b504_8B/temperature/config"
        );
        assert_eq!(config["state_topic"], "auriol/8B/state");
        assert_eq!(config["value_template"], "{{ value_json.temperature }}");
        assert_eq!(config["availability"][1]["topic"], "auriol/8B/availability");
        let battery: Value = serde_json::from_str(&messages[2].payload).unwrap();
        assert_eq!(
            battery["value_template"],
            "{{ 'ON' if value_json.battery_low else 'OFF' }}"
        );
    }

    #[test]
    fn removal_covers_every_message() {
        let mut sent: Vec<_> = TOPICS.messages(&heard(), true).into_iter().map(|m| m.topic).collect();
        let mut removed: Vec<_> = TOPICS.removal(0x8B).into_iter().map(|m| m.topic).collect();
        sent.sort();
        removed.sort();
        assert_eq!(sent, removed);
    }
}
