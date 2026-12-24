//! Writes an uploaded firmware image to the inactive slot.

use std::{
    ffi::CStr,
    sync::{Arc, atomic::Ordering::Relaxed},
};

use axum::body::Bytes;
use esp_idf_svc::ota::{EspFirmwareInfoLoad, EspOta};
use esp_idf_sys as sys;
use esp32auriol::update_allowed;
use log::info;
use tokio::sync::{mpsc, oneshot};

use super::{app::App, spawn_once};

/// First byte of every ESP image.
const IMAGE_MAGIC: u8 = 0xE9;

/// The image is written on a task of its own: erasing flash takes long and would stall the web server.
pub struct Update {
    pub data: mpsc::Sender<Bytes>,
    /// The new version, or why the image was refused.
    pub result: oneshot::Receiver<Result<String, String>>,
}

pub fn start(app: Arc<App>) -> Result<Update, String> {
    if app.updating.swap(true, Relaxed) {
        return Err("An update is already running".into());
    }
    let (data, chunks) = mpsc::channel(1);
    let (done, result) = oneshot::channel();
    let task = app.clone();
    let spawned = spawn_once(c"update", 8 * 1024, move || {
        let outcome = write(chunks).map_err(|e| format!("{e:#}"));
        match &outcome {
            Ok(version) => {
                info!("Update: version {version} written");
                task.restart_in(2);
            }
            Err(e) => log::warn!("Update refused: {e}"),
        }
        let _ = done.send(outcome);
        task.updating.store(false, Relaxed);
    });
    if let Err(e) = spawned {
        app.updating.store(false, Relaxed);
        return Err(format!("The update could not start: {e}"));
    }
    Ok(Update { data, result })
}

fn write(mut chunks: mpsc::Receiver<Bytes>) -> anyhow::Result<String> {
    let mut start = Vec::new();
    let version = loop {
        let chunk = chunks
            .blocking_recv()
            .ok_or_else(|| anyhow::anyhow!("The file is not a firmware image"))?;
        start.extend_from_slice(&chunk);
        anyhow::ensure!(start.first() == Some(&IMAGE_MAGIC), "The file is not a firmware image");
        if let Some(info) = EspFirmwareInfoLoad.fetch_native(&start) {
            anyhow::ensure!(
                info.app_desc.magic_word == sys::ESP_APP_DESC_MAGIC_WORD,
                "The file is not an application image"
            );
            let text = |field: &[core::ffi::c_char]| {
                CStr::from_bytes_until_nul(field).map(|s| s.to_string_lossy().into_owned())
            };
            let name = text(&info.app_desc.project_name)?;
            let version = text(&info.app_desc.version)?;
            anyhow::ensure!(name == env!("CARGO_PKG_NAME"), "This is firmware for {name:?}");
            let current = env!("CARGO_PKG_VERSION");
            anyhow::ensure!(
                update_allowed(current, &version),
                "Version {version} is older than {current}"
            );
            break version;
        }
        anyhow::ensure!(start.len() < 4096, "The file is not a firmware image");
    };
    info!("Update: receiving version {version}");
    let mut ota = EspOta::new()?;
    // Erases as the image arrives.
    let mut update = ota.initiate_update_with_known_size(sys::OTA_WITH_SEQUENTIAL_WRITES as usize)?;
    update.write(&start)?;
    drop(start);
    while let Some(chunk) = chunks.blocking_recv() {
        update.write(&chunk)?;
    }
    // Verifies the checksum of the image, so an incomplete upload is refused here.
    update
        .finish()
        .map_err(|e| anyhow::anyhow!("The image is incomplete or damaged ({e})"))?
        .activate()?;
    Ok(version)
}
