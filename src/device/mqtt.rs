//! MQTT publisher, plain or over TLS. For the transmitter it also subscribes to topics.

use std::{
    collections::BTreeMap,
    ffi::CString,
    hash::{DefaultHasher, Hash, Hasher},
    sync::atomic::Ordering::Relaxed,
    thread::sleep,
    time::{Duration, Instant},
};

use esp32temp::{
    publish::{Kind, Message, Topics},
    relay::{self, Relay},
    sensor::Measurement,
    settings::Mqtt,
    transmit::Value,
};
use log::{info, warn};

use super::{
    app::{App, uptime_ms, uptime_s, utc},
    http,
    mqtt_client::{Client, Incoming, Trust, set_global_store},
};

const TICK: Duration = Duration::from_millis(300);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);
const QUEUE_TIMEOUT: Duration = Duration::from_secs(20);
/// Longer than a TLS handshake takes. A broker that does not answer keeps web requests waiting for no longer than this.
const HANDSHAKE: Duration = Duration::from_secs(3);
/// For the clock to be set. Without it nobody knows how old a stored message is, and the broker sends those only once.
const CLOCK_TIMEOUT: Duration = Duration::from_secs(20);

/// For the broker to tell which sensors it has.
const RECALL_TIME: Duration = Duration::from_secs(2);

pub fn run(app: &App) -> anyhow::Result<()> {
    let mut backoff = 1;
    // Sensors with retained messages on the broker by their keys, kept across connections to remove those no longer passed on.
    let mut announced = BTreeMap::new();
    let mut waiting = false;
    loop {
        sleep(TICK);
        if app.mqtt_changed.swap(false, Relaxed) {
            backoff = 1;
        }
        let settings = app.with_settings(|s| s.mqtt.clone());
        if !settings.enabled || app.setup.load(Relaxed) || app.address().is_none() || paused(app) {
            continue;
        }
        if settings.tls() && settings.verify && utc().is_none() {
            // No certificate is valid before the clock is set.
            if !std::mem::replace(&mut waiting, true) {
                info!("MQTT: waiting for the time before connecting over TLS");
            }
            continue;
        }
        waiting = false;
        let end = session(app, &settings, &mut announced);
        if app.mqtt_online.swap(false, Relaxed) {
            backoff = 1;
        }
        if app.mqtt_changed.load(Relaxed) {
            continue;
        }
        let reason = end.map_or_else(|e| format!("{e:#}"), Into::into);
        warn!("MQTT: {reason}; next attempt in {backoff} s");
        let retry = Instant::now();
        while retry.elapsed() < Duration::from_secs(backoff) && !app.mqtt_changed.load(Relaxed) {
            sleep(TICK);
        }
        backoff = (backoff * 2).min(60);
    }
}

/// An update over HTTPS needs the memory that this client takes, most of all for one with TLS.
fn paused(app: &App) -> bool {
    app.updating.load(Relaxed)
}

fn hash(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// Queues a retained message, once there is room. Several sensors at once have more to send than the queue holds.
fn retain(client: &Client, topic: &str, payload: &str) -> anyhow::Result<()> {
    let started = Instant::now();
    while !client.retain(topic, payload)? {
        anyhow::ensure!(!client.ended(), "connection lost");
        anyhow::ensure!(started.elapsed() < QUEUE_TIMEOUT, "the broker takes no messages");
        sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// Hands a value on to the transmitter.
fn take(app: &App, relays: &[Relay], message: &Incoming) {
    let parsed = relay::parse(&message.payload, message.retained, utc());
    for relay in relays.iter().filter(|r| r.topic == message.topic) {
        let result = parsed.map_err(String::from).and_then(|(measured, age_s)| {
            let now_ms = uptime_ms() as i64;
            let value = Value {
                measured: Measurement {
                    channel: Some(relay.channel),
                    ..measured
                },
                updated_ms: now_ms.saturating_sub_unsigned(age_s.saturating_mul(1000)),
                max_age_ms: Some(relay.max_age_ms()),
            };
            app.with_schedule(|s| s.set(relay.id, value, now_ms))
        });
        if let Err(e) = result {
            warn!("MQTT: {} for {} is not used: {e}", message.topic, relay.id);
        }
    }
}

/// Finds the sensors without a name that were announced before a restart. Otherwise they would stay on the broker for good, and
/// online if they were then.
fn recall(app: &App, client: &Client, topics: &Topics, announced: &mut BTreeMap<String, Kind>) -> anyhow::Result<()> {
    let filter = topics.all_availability();
    client.subscribe(&filter)?;
    let started = Instant::now();
    while started.elapsed() < RECALL_TIME && !client.ended() {
        while let Some(message) = client.receive() {
            if let Some(id) = topics.unnamed(&message.topic).filter(|_| message.retained) {
                app.with_registry(|r, _| r.remember(id));
                let humidity = id.has_humidity();
                announced.insert(id.to_string(), Kind { id, humidity });
            }
        }
        sleep(Duration::from_millis(50));
    }
    client.unsubscribe(&filter)
}

/// One connection, until it ends. Returns why.
fn session(app: &App, m: &Mqtt, announced: &mut BTreeMap<String, Kind>) -> anyhow::Result<&'static str> {
    let topics = Topics {
        root: &m.topic,
        device: &app.id,
    };
    let status = topics.status();
    let trust = match (m.tls() && m.verify, m.ca.is_empty()) {
        (false, _) => Trust::Unchecked,
        (true, true) => Trust::PublicCas,
        (true, false) => Trust::GlobalStore,
    };
    // Only this client uses the global CA store, and no client exists now.
    set_global_store(
        match trust {
            Trust::GlobalStore => Some(CString::new(m.ca.as_str())?),
            _ => None,
        }
        .as_deref(),
    )?;
    let mut room = http::Room::new();
    let client = Client::start(m, &format!("esp32temp-{}", app.id), &trust, &status)?;

    let started = Instant::now();
    while !client.connected() {
        if client.ended() {
            return Ok("connection failed");
        }
        if started.elapsed() > CONNECT_TIMEOUT {
            return Ok("no answer from the broker");
        }
        if paused(app) {
            return Ok("paused for an update");
        }
        if started.elapsed() > HANDSHAKE {
            room.share();
        }
        sleep(TICK);
    }
    room.share();
    app.mqtt_online.store(true, Relaxed);
    let unchecked = if m.tls() && !m.verify {
        ", without checking its certificate"
    } else {
        ""
    };
    info!("MQTT: publishing to {} under {}{unchecked}", m.uri, m.topic);
    retain(&client, &status, "online")?;

    // An earlier version, or this one before the sensor got its name, used the ID. What was sent since the start is in
    // `announced`.
    if announced.is_empty() {
        recall(app, &client, &topics, announced)?;
        for sensor in app.with_registry(|r, s| r.published(s, uptime_s())) {
            let id = sensor.id.to_string();
            if id != sensor.key {
                for message in topics.removal(&id, (&sensor).into(), None) {
                    retain(&client, &message.topic, "")?;
                }
            }
        }
    }

    // Everything is sent once per connection, then what changes.
    // Topics and payloads as hashes: the messages of 24 sensors would need more memory than there is.
    let mut sent = BTreeMap::new();
    let mut send = |message: Message| -> anyhow::Result<()> {
        let (topic, payload) = (hash(&message.topic), hash(&message.payload));
        if sent.get(&topic) != Some(&payload) {
            retain(&client, &message.topic, &message.payload)?;
            sent.insert(topic, payload);
        }
        Ok(())
    };
    let relays = app.with_settings(|s| {
        let sends = s.radio && s.transmit;
        if sends { s.relays.clone() } else { Vec::new() }
    });
    let connected = Instant::now();
    let mut subscribed = false;
    // Until the first messages are on their way.
    let mut room = Some(room);
    while !client.ended() {
        if !subscribed && (utc().is_some() || connected.elapsed() > CLOCK_TIMEOUT) {
            subscribed = true;
            for relay in &relays {
                client.subscribe(&relay.topic)?;
                info!("MQTT: {} is sent as {}", relay.topic, relay.id);
            }
        }
        while let Some(message) = client.receive() {
            take(app, &relays, &message);
        }
        if app.address().is_none() {
            return Ok("Wi-Fi is down");
        }
        if paused(app) {
            return Ok("paused for an update");
        }
        if app.mqtt_changed.load(Relaxed) {
            // The new settings may use another broker or topic: leave nothing behind here.
            for (key, kind) in std::mem::take(announced) {
                for message in topics.removal(&key, kind, None) {
                    retain(&client, &message.topic, "")?;
                }
            }
            retain(&client, &status, "offline")?;
            let started = Instant::now();
            while !client.idle() && !client.ended() && started.elapsed() < QUEUE_TIMEOUT {
                sleep(TICK);
            }
            return Ok("settings changed");
        }
        // As in versions 1 and 2, once a minute.
        send(Message {
            topic: topics.uptime(),
            payload: format!("{{ \"uptime\": {} }}", uptime_s() / 60 * 60),
        })?;
        let sensors = app.with_registry(|r, s| r.published(s, uptime_s()));
        let current: BTreeMap<String, Kind> = sensors.iter().map(|p| (p.key.clone(), p.into())).collect();
        for (key, kind) in &*announced {
            if current.get(key) != Some(kind) {
                for message in topics.removal(key, *kind, current.get(key).copied()) {
                    send(message)?;
                }
            }
        }
        for sensor in &sensors {
            for message in topics.messages(sensor, m.discovery) {
                send(message)?;
            }
        }
        *announced = current;
        sleep(TICK);
        drop(room.take());
    }
    Ok("connection lost")
}
