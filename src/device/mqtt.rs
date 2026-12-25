//! MQTT publisher, plain or over TLS.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::CString,
    sync::atomic::Ordering::Relaxed,
    thread::sleep,
    time::{Duration, Instant},
};

use esp32temp::{
    publish::{Message, Topics},
    sensor::SensorId,
    settings::Mqtt,
};
use log::{info, warn};

use super::{
    app::{App, uptime_s, utc},
    mqtt_client::{Client, Trust, set_global_store},
};

const TICK: Duration = Duration::from_millis(300);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);

pub fn run(app: &App) -> anyhow::Result<()> {
    let mut backoff = 1;
    // Sensors with retained messages on the broker, kept across connections to remove those no longer passed on.
    let mut announced = BTreeSet::new();
    let mut waiting = false;
    loop {
        sleep(TICK);
        if app.mqtt_changed.swap(false, Relaxed) {
            backoff = 1;
        }
        let settings = app.with_settings(|s| s.mqtt.clone());
        if !settings.enabled || app.setup.load(Relaxed) || app.address().is_none() || paused(app, &settings) {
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

/// There is not enough memory for two TLS sessions, and an update may need one.
fn paused(app: &App, m: &Mqtt) -> bool {
    m.tls() && app.updating.load(Relaxed)
}

/// One connection, until it ends. Returns why.
fn session(app: &App, m: &Mqtt, announced: &mut BTreeSet<SensorId>) -> anyhow::Result<&'static str> {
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
    let client = Client::start(m, &format!("esp32temp-{}", app.id), &trust, &status)?;

    let started = Instant::now();
    while !client.connected() {
        if client.ended() {
            return Ok("connection failed");
        }
        if started.elapsed() > CONNECT_TIMEOUT {
            return Ok("no answer from the broker");
        }
        sleep(TICK);
    }
    app.mqtt_online.store(true, Relaxed);
    let unchecked = if m.tls() && !m.verify {
        ", without checking its certificate"
    } else {
        ""
    };
    info!("MQTT: publishing to {} under {}{unchecked}", m.uri, m.topic);
    client.retain(&status, "online")?;

    // Everything is sent once per connection, then what changes.
    let mut sent = BTreeMap::<String, String>::new();
    let mut send = |message: Message| -> anyhow::Result<()> {
        if sent.get(&message.topic) != Some(&message.payload) {
            client.retain(&message.topic, &message.payload)?;
            sent.insert(message.topic, message.payload);
        }
        Ok(())
    };
    while !client.ended() {
        if app.address().is_none() {
            return Ok("Wi-Fi is down");
        }
        if paused(app, m) {
            return Ok("paused for an update");
        }
        if app.mqtt_changed.load(Relaxed) {
            // The new settings may use another broker or topic: leave nothing behind here.
            for id in std::mem::take(announced) {
                for message in topics.removal(id) {
                    client.retain(&message.topic, "")?;
                }
            }
            client.retain(&status, "offline")?;
            sleep(Duration::from_secs(1));
            return Ok("settings changed");
        }
        // As in versions 1 and 2, once a minute.
        send(Message {
            topic: topics.uptime(),
            payload: format!("{{ \"uptime\": {} }}", uptime_s() / 60 * 60),
        })?;
        let sensors = app.with_registry(|r, s| r.published(s, uptime_s()));
        let current: BTreeSet<SensorId> = sensors.iter().map(|p| p.id).collect();
        for id in announced.difference(&current) {
            for message in topics.removal(*id) {
                send(message)?;
            }
        }
        for sensor in &sensors {
            for message in topics.messages(sensor, m.discovery) {
                send(message)?;
            }
        }
        *announced = current;
        sleep(TICK);
    }
    Ok("connection lost")
}
