//! A thin wrapper of ESP-IDF's MQTT client, which connects once.
//!
//! The one in esp-idf-svc 0.54.2 panics on events it does not know, such as the keepalives esp-mqtt 1.2 reports.

use std::{
    ffi::{CStr, CString, c_void},
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
};

use esp_idf_sys as sys;
use esp32temp::settings::Mqtt;
use log::{info, warn};

/// A TLS 1.3 handshake runs on this stack.
const STACK: i32 = 12 * 1024;
const AT_LEAST_ONCE: i32 = 1;
const QUEUE_FULL: i32 = -2;
/// Of the client. Longer messages come in pieces.
const BUFFER: i32 = 1024;
/// Messages that may wait to be taken. After a restart, the broker sends one for each sensor at once.
const INBOX: usize = 32;

/// How to tell that the broker is who it should be.
pub enum Trust {
    /// By a certificate in the global CA store.
    GlobalStore,
    /// By one of the public certificate authorities.
    PublicCas,
    /// Not at all: see CONFIG_ESP_TLS_SKIP_SERVER_CERT_VERIFY.
    Unchecked,
}

/// A message of a topic subscribed to.
pub struct Incoming {
    pub topic: String,
    pub payload: Vec<u8>,
    /// It was stored by the broker, maybe long ago.
    pub retained: bool,
}

struct State {
    connected: AtomicBool,
    ended: AtomicBool,
    inbox: SyncSender<Incoming>,
}

pub struct Client {
    handle: sys::esp_mqtt_client_handle_t,
    /// The event handler has its address, so it must not move.
    state: Box<State>,
    incoming: Receiver<Incoming>,
}

impl Client {
    /// Starts to connect. The broker sets `will_topic` to "offline" if the connection is lost.
    pub fn start(m: &Mqtt, id: &str, trust: &Trust, will_topic: &str) -> anyhow::Result<Self> {
        let uri = CString::new(m.uri.as_str())?;
        let id = CString::new(id)?;
        let username = CString::new(m.username.as_str())?;
        let password = CString::new(m.password.as_str())?;
        let will_topic = CString::new(will_topic)?;

        let mut config = sys::esp_mqtt_client_config_t::default();
        config.broker.address.uri = uri.as_ptr();
        config.broker.verification.use_global_ca_store = matches!(trust, Trust::GlobalStore);
        config.broker.verification.crt_bundle_attach =
            matches!(trust, Trust::PublicCas).then_some(sys::esp_crt_bundle_attach);
        config.credentials.client_id = id.as_ptr();
        if !m.username.is_empty() {
            config.credentials.username = username.as_ptr();
        }
        if !m.password.is_empty() {
            config.credentials.authentication.password = password.as_ptr();
        }
        config.session.protocol_ver = sys::esp_mqtt_protocol_ver_t_MQTT_PROTOCOL_V_3_1_1;
        config.session.keepalive = 30;
        config.session.last_will.topic = will_topic.as_ptr();
        config.session.last_will.msg = c"offline".as_ptr();
        config.session.last_will.qos = AT_LEAST_ONCE;
        config.session.last_will.retain = 1;
        config.network.disable_auto_reconnect = true;
        config.network.timeout_ms = 10_000;
        config.task.stack_size = STACK;
        config.buffer.size = BUFFER;
        config.outbox.limit = 16 * 1024;

        // The client copies the configuration and its strings.
        let handle = unsafe { sys::esp_mqtt_client_init(&config) };
        anyhow::ensure!(!handle.is_null(), "cannot create a client");
        let (inbox, incoming) = sync_channel(INBOX);
        let client = Self {
            handle,
            state: Box::new(State {
                connected: AtomicBool::new(false),
                ended: AtomicBool::new(false),
                inbox,
            }),
            incoming,
        };
        let state = std::ptr::from_ref(&*client.state).cast_mut().cast();
        sys::esp!(unsafe {
            sys::esp_mqtt_client_register_event(handle, sys::esp_mqtt_event_id_t_MQTT_EVENT_ANY, Some(on_event), state)
        })?;
        sys::esp!(unsafe { sys::esp_mqtt_client_start(handle) })?;
        Ok(client)
    }

    pub fn connected(&self) -> bool {
        self.state.connected.load(Relaxed)
    }

    pub fn ended(&self) -> bool {
        self.state.ended.load(Relaxed)
    }

    /// Queues a retained message. Returns false if the queue is full.
    pub fn retain(&self, topic: &str, payload: &str) -> anyhow::Result<bool> {
        let topic = CString::new(topic)?;
        // With a length of 0 the client looks for the end of a C string instead.
        let payload = CString::new(payload)?;
        let (data, len) = (payload.as_ptr(), payload.as_bytes().len() as i32);
        let id =
            unsafe { sys::esp_mqtt_client_enqueue(self.handle, topic.as_ptr(), data, len, AT_LEAST_ONCE, 1, true) };
        anyhow::ensure!(id >= 0 || id == QUEUE_FULL, "cannot queue a message ({id})");
        Ok(id >= 0)
    }

    pub fn subscribe(&self, topic: &str) -> anyhow::Result<()> {
        let name = CString::new(topic)?;
        let id = unsafe { sys::esp_mqtt_client_subscribe_single(self.handle, name.as_ptr(), AT_LEAST_ONCE) };
        anyhow::ensure!(id >= 0, "cannot subscribe to {topic} ({id})");
        Ok(())
    }

    pub fn unsubscribe(&self, topic: &str) -> anyhow::Result<()> {
        let name = CString::new(topic)?;
        let id = unsafe { sys::esp_mqtt_client_unsubscribe(self.handle, name.as_ptr()) };
        anyhow::ensure!(id >= 0, "cannot unsubscribe from {topic} ({id})");
        Ok(())
    }

    /// The next message that has arrived, if any.
    pub fn receive(&self) -> Option<Incoming> {
        self.incoming.try_recv().ok()
    }

    /// Whether the broker has everything.
    pub fn idle(&self) -> bool {
        unsafe { sys::esp_mqtt_client_get_outbox_size(self.handle) == 0 }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // Stops the client's task first, so the event handler does not run after this.
        unsafe { sys::esp_mqtt_client_destroy(self.handle) };
    }
}

/// Runs on the client's task. `state` lives until the client is destroyed.
unsafe extern "C" fn on_event(state: *mut c_void, _: *const std::ffi::c_char, id: i32, event: *mut c_void) {
    let state = unsafe { &*state.cast::<State>() };
    match id {
        sys::esp_mqtt_event_id_t_MQTT_EVENT_CONNECTED => {
            let unused = unsafe { sys::uxTaskGetStackHighWaterMark(null_mut()) };
            info!("MQTT: connected, {unused} of {STACK} bytes of stack unused");
            state.connected.store(true, Relaxed);
        }
        sys::esp_mqtt_event_id_t_MQTT_EVENT_DISCONNECTED | sys::esp_mqtt_event_id_t_MQTT_EVENT_ERROR => {
            state.ended.store(true, Relaxed);
        }
        sys::esp_mqtt_event_id_t_MQTT_EVENT_DATA => {
            let event = unsafe { &*event.cast::<sys::esp_mqtt_event_t>() };
            if event.data_len != event.total_data_len {
                // Only the first piece has the topic.
                if event.current_data_offset == 0 {
                    warn!("MQTT: a message of {} bytes is too long", event.total_data_len);
                }
                return;
            }
            let message = Incoming {
                topic: String::from_utf8_lossy(unsafe { bytes(event.topic, event.topic_len) }).into_owned(),
                payload: unsafe { bytes(event.data, event.data_len) }.to_vec(),
                retained: event.retain,
            };
            // Must not wait, as the client takes care of the connection meanwhile.
            if state.inbox.try_send(message).is_err() {
                warn!("MQTT: messages arrive too fast, one is lost");
            }
        }
        _ => {}
    }
}

/// The bytes must stay valid while they are used.
unsafe fn bytes<'a>(data: *const std::ffi::c_char, len: i32) -> &'a [u8] {
    if data.is_null() || len <= 0 {
        return &[];
    }
    unsafe { std::slice::from_raw_parts(data.cast(), len as usize) }
}

/// Sets the certificate that `Trust::GlobalStore` uses. No client may exist.
pub fn set_global_store(pem: Option<&CStr>) -> Result<(), sys::EspError> {
    unsafe { sys::esp_tls_free_global_ca_store() };
    let Some(pem) = pem else { return Ok(()) };
    let bytes = pem.to_bytes_with_nul();
    sys::esp!(unsafe { sys::esp_tls_set_global_ca_store(bytes.as_ptr(), bytes.len() as u32) })
}
