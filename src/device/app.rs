//! State shared by the tasks.

use std::{
    net::Ipv4Addr,
    sync::{
        Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed},
        mpsc::Sender,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use esp_idf_svc::nvs::{EspCustomNvs, EspCustomNvsPartition};
use esp_idf_sys as sys;
use esp32temp::{
    esphome::View,
    registry::Registry,
    settings::{Effect, MAX_JSON, Settings},
    transmit::Schedule,
};
use log::{info, warn};

use super::board::MODEL;

const SETTINGS_KEY: &str = "settings";
const SETUP_KEY: &str = "setup_once";

pub struct App {
    /// Last three bytes of the MAC address in hex.
    pub id: String,
    pub mac: String,
    store: Mutex<EspCustomNvs>,
    settings: Mutex<Settings>,
    registry: Mutex<Registry>,
    /// The sensors this device acts as.
    schedule: Mutex<Schedule>,
    address: Mutex<Option<Ipv4Addr>>,
    pub wifi_dbm: AtomicI32,
    /// The setup access point is on.
    pub setup: AtomicBool,
    /// The CC1101 answered.
    pub radio_found: AtomicBool,
    /// Keys for the receiver, as typed on the console. Without one nobody takes them.
    pub keys: Sender<u8>,
    wired_gpios: OnceLock<Vec<u8>>,
    pub mqtt_online: AtomicBool,
    /// The MQTT settings changed: end the session and start with the new ones.
    pub mqtt_changed: AtomicBool,
    pub esphome_clients: AtomicU32,
    pub updating: AtomicBool,
    /// Uptime in seconds at which to restart; 0: not planned.
    restart_at: AtomicU32,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn uptime_ms() -> u64 {
    (unsafe { sys::esp_timer_get_time() } / 1000) as u64
}

pub fn uptime_s() -> u64 {
    uptime_ms() / 1000
}

/// Unix time once NTP has set the clock.
pub fn utc() -> Option<u64> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    (now > 1_750_000_000).then_some(now)
}

impl App {
    pub fn new(keys: Sender<u8>) -> anyhow::Result<Self> {
        let store = EspCustomNvs::new(EspCustomNvsPartition::take("settings")?, "esp32temp", true)?;
        let mut buffer = vec![0; MAX_JSON];
        let settings = match store.get_blob(SETTINGS_KEY, &mut buffer)? {
            None => {
                info!("No settings stored, using defaults");
                let mut settings = Settings::default();
                // From the environment of the build, if set there.
                settings.wifi.ssid = option_env!("WIFI_SSID").unwrap_or_default().into();
                settings.wifi.password = option_env!("WIFI_PASS").unwrap_or_default().into();
                settings
            }
            Some(json) => serde_json::from_slice(json).unwrap_or_else(|e| {
                // Without the network password the device then opens its setup network.
                warn!("Stored settings are unreadable, using defaults: {e}");
                Settings::default()
            }),
        };
        let mut mac = [0; 6];
        sys::esp!(unsafe { sys::esp_efuse_mac_get_default(mac.as_mut_ptr()) })?;
        let hex: Vec<_> = mac.iter().map(|b| format!("{b:02X}")).collect();
        Ok(Self {
            id: hex[3..].concat().to_lowercase(),
            mac: hex.join(":"),
            store: Mutex::new(store),
            settings: Mutex::new(settings),
            registry: Mutex::default(),
            schedule: Mutex::default(),
            address: Mutex::default(),
            wifi_dbm: AtomicI32::new(0),
            setup: AtomicBool::new(false),
            radio_found: AtomicBool::new(false),
            keys,
            wired_gpios: OnceLock::new(),
            mqtt_online: AtomicBool::new(false),
            mqtt_changed: AtomicBool::new(false),
            esphome_clients: AtomicU32::new(0),
            updating: AtomicBool::new(false),
            restart_at: AtomicU32::new(0),
        })
    }

    pub fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }

    pub fn with_settings<T>(&self, read: impl FnOnce(&Settings) -> T) -> T {
        read(&lock(&self.settings))
    }

    /// Lock order: settings before registry.
    pub fn with_registry<T>(&self, work: impl FnOnce(&mut Registry, &Settings) -> T) -> T {
        let settings = lock(&self.settings);
        work(&mut lock(&self.registry), &settings)
    }

    pub fn with_schedule<T>(&self, work: impl FnOnce(&mut Schedule) -> T) -> T {
        work(&mut lock(&self.schedule))
    }

    pub fn hostname(&self) -> String {
        self.with_settings(|s| {
            if s.hostname.is_empty() {
                format!("esp32temp-{}", self.id)
            } else {
                s.hostname.clone()
            }
        })
    }

    pub fn address(&self) -> Option<Ipv4Addr> {
        *lock(&self.address)
    }

    pub fn set_address(&self, address: Option<Ipv4Addr>) {
        *lock(&self.address) = address;
    }

    /// The pins searched for wired sensors.
    pub fn wired_gpios(&self) -> &[u8] {
        self.wired_gpios.get().map_or(&[], Vec::as_slice)
    }

    pub fn set_wired_gpios(&self, gpios: Vec<u8>) {
        let _ = self.wired_gpios.set(gpios);
    }

    /// Applies and stores a JSON patch. An error message is for the user.
    pub fn change_settings(&self, patch: &[u8]) -> Result<Effect, String> {
        let mut current = lock(&self.settings);
        let new = current.patched(patch)?;
        let effect = current.effect(&new);
        if *current != new {
            let json = serde_json::to_vec(&new).map_err(|e| e.to_string())?;
            if json.len() > MAX_JSON {
                return Err("The settings are too large to store".into());
            }
            lock(&self.store)
                .set_blob(SETTINGS_KEY, &json)
                .map_err(|e| format!("The settings could not be stored: {e}"))?;
            let removed = std::mem::replace(&mut *current, new).relays;
            for relay in removed {
                if current.relays.iter().all(|r| r.id != relay.id) {
                    self.with_schedule(|s| s.remove(relay.id));
                }
            }
        }
        drop(current);
        if effect.mqtt {
            self.mqtt_changed.store(true, Relaxed);
        }
        if effect.restart {
            self.restart_in(2);
        }
        Ok(effect)
    }

    pub fn factory_reset(&self) -> anyhow::Result<()> {
        lock(&self.store).remove(SETTINGS_KEY)?;
        self.restart_in(2);
        Ok(())
    }

    /// Open the setup network after the next restart, whatever the settings.
    pub fn request_setup(&self) -> anyhow::Result<()> {
        lock(&self.store).set_u8(SETUP_KEY, 1)?;
        self.restart_in(0);
        Ok(())
    }

    pub fn take_setup_request(&self) -> bool {
        lock(&self.store).remove(SETUP_KEY).unwrap_or(false)
    }

    pub fn restart_in(&self, seconds: u32) {
        self.restart_at.store(uptime_s() as u32 + seconds.max(1), Relaxed);
    }

    pub fn restart_due(&self) -> bool {
        let at = self.restart_at.load(Relaxed);
        at != 0 && uptime_s() as u32 >= at
    }

    pub fn view(&self) -> View {
        View {
            name: self.hostname(),
            friendly_name: format!("esp32temp {}", self.id),
            mac: self.mac.clone(),
            uptime_s: uptime_s(),
            wifi_dbm: Some(self.wifi_dbm.load(Relaxed)).filter(|dbm| *dbm != 0),
            model: MODEL,
            sensors: self.with_registry(|r, s| r.published(s, uptime_s())),
        }
    }
}
