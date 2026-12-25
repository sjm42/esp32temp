//! Input over USB serial: keys for the receiver, and settings as one line of JSON.

use std::sync::mpsc::Sender;

use esp32temp::settings::MAX_JSON;
use log::{info, warn};

use super::app::App;

pub struct Console {
    /// To the receiver, which is gone if there is no radio.
    keys: Sender<u8>,
    /// A line of settings being typed.
    line: Vec<u8>,
}

impl Console {
    pub fn new(keys: Sender<u8>) -> Self {
        Self { keys, line: Vec::new() }
    }

    /// Handles what was typed.
    pub fn poll(&mut self, app: &App) {
        while let Some(key) = read_key() {
            // Whoever holds the USB cable can replace the firmware anyway, so settings need no token here.
            if key == b'{' || !self.line.is_empty() {
                if key != b'\n' && self.line.len() < MAX_JSON {
                    self.line.push(key);
                    continue;
                }
                match app.change_settings(&std::mem::take(&mut self.line)) {
                    Ok(effect) => info!("Settings stored{}", if effect.restart { ", restarting" } else { "" }),
                    Err(e) => warn!("Settings not changed: {e}"),
                }
            } else if !matches!(key, b'\r' | b'\n') && self.keys.send(key).is_err() {
                println!("The radio is off. Settings can be sent as one line of JSON.");
            }
        }
    }
}

/// The console does not block: without input, the read fails with EWOULDBLOCK.
fn read_key() -> Option<u8> {
    let mut key = 0u8;
    let n = unsafe { esp_idf_sys::read(0, (&raw mut key).cast(), 1) };
    (n == 1).then_some(key)
}
