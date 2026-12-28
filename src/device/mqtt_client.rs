//! A thin wrapper of ESP-IDF's MQTT client, which connects once and only publishes.
//!
//! The one in esp-idf-svc 0.54.2 panics on events it does not know, such as the keepalives esp-mqtt 1.2 reports.

use std::{
    ffi::{CStr, CString, c_void},
    ptr::null_mut,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

use esp_idf_sys as sys;
use esp32temp::settings::Mqtt;
use log::info;

/// A TLS 1.3 handshake runs on this stack.
const STACK: i32 = 12 * 1024;
const AT_LEAST_ONCE: i32 = 1;
const QUEUE_FULL: i32 = -2;

/// How to tell that the broker is who it should be.
pub enum Trust {
    /// By a certificate in the global CA store.
    GlobalStore,
    /// By one of the public certificate authorities.
    PublicCas,
    /// Not at all: see CONFIG_ESP_TLS_SKIP_SERVER_CERT_VERIFY.
    Unchecked,
}

#[derive(Default)]
struct State {
    connected: AtomicBool,
    ended: AtomicBool,
}

pub struct Client {
    handle: sys::esp_mqtt_client_handle_t,
    /// The event handler has its address, so it must not move.
    state: Box<State>,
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
        config.buffer.size = 1024;
        config.outbox.limit = 16 * 1024;

        // The client copies the configuration and its strings.
        let handle = unsafe { sys::esp_mqtt_client_init(&config) };
        anyhow::ensure!(!handle.is_null(), "cannot create a client");
        let client = Self {
            handle,
            state: Box::default(),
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
unsafe extern "C" fn on_event(state: *mut c_void, _: *const std::ffi::c_char, id: i32, _: *mut c_void) {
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
        _ => {}
    }
}

/// Sets the certificate that `Trust::GlobalStore` uses. No client may exist.
pub fn set_global_store(pem: Option<&CStr>) -> Result<(), sys::EspError> {
    unsafe { sys::esp_tls_free_global_ca_store() };
    let Some(pem) = pem else { return Ok(()) };
    let bytes = pem.to_bytes_with_nul();
    sys::esp!(unsafe { sys::esp_tls_set_global_ca_store(bytes.as_ptr(), bytes.len() as u32) })
}
