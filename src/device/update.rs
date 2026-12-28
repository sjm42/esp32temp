//! Writes a firmware image, uploaded or from a URL, to the inactive slot.

use std::{
    ffi::CStr,
    sync::{Arc, atomic::Ordering::Relaxed},
    thread::sleep,
    time::{Duration, Instant},
};

use axum::body::Bytes;
use esp_idf_svc::{
    http::{
        Method,
        client::{Configuration, EspHttpConnection, FollowRedirectsPolicy},
    },
    ota::{EspFirmwareInfoLoad, EspOta},
};
use esp_idf_sys as sys;
use esp32temp::update_allowed;
use log::info;
use tokio::sync::{mpsc, oneshot};

use super::{app::App, crash, http, spawn_once};

/// First byte of every ESP image.
const IMAGE_MAGIC: u8 = 0xE9;
/// Where the image header names the chip, as two bytes.
const CHIP_ID_AT: usize = 12;

/// The new version, or why the image was refused.
pub type Outcome = oneshot::Receiver<Result<String, String>>;

const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(200);

/// Takes an image piece by piece.
pub fn upload(app: Arc<App>) -> Result<(mpsc::Sender<Bytes>, Outcome), String> {
    let (data, mut chunks) = mpsc::channel(1);
    let outcome = start(app, 8 * 1024, move || write(|| Ok(chunks.blocking_recv())))?;
    Ok((data, outcome))
}

/// With `verify` off, any certificate of an https server is accepted, such as a self-signed one.
pub fn download(app: Arc<App>, url: String, verify: bool) -> Result<Outcome, String> {
    // A TLS handshake runs on this stack, and uses 5 KB of it.
    start(app.clone(), 8 * 1024, move || {
        let started = Instant::now();
        // MQTT makes room for this.
        while app.mqtt_online.load(Relaxed) && started.elapsed() < Duration::from_secs(5) {
            sleep(Duration::from_millis(100));
        }
        let mut connection = open(url, verify)?;
        write(|| {
            anyhow::ensure!(started.elapsed() < DOWNLOAD_TIMEOUT, "The download took too long");
            let mut data = vec![0; 4096];
            let n = connection.read(&mut data).map_err(failed)?;
            data.truncate(n);
            Ok((n > 0).then(|| data.into()))
        })
    })
}

fn failed(e: sys::EspError) -> anyhow::Error {
    anyhow::anyhow!("The download failed: {e}")
}

/// Follows redirects with a new connection each time. ESP-IDF's client crashes if one is reused after a reply with a body.
fn open(mut url: String, verify: bool) -> anyhow::Result<EspHttpConnection> {
    if !verify && url.starts_with("https://") {
        info!("Update: downloading without checking the server's certificate");
    }
    let mut attempts = 0;
    for _ in 0..8 {
        let mut connection = EspHttpConnection::new(&Configuration {
            timeout: Some(Duration::from_secs(20)),
            follow_redirects_policy: FollowRedirectsPolicy::FollowNone,
            // Without any, nothing is checked: see CONFIG_ESP_TLS_SKIP_SERVER_CERT_VERIFY.
            crt_bundle_attach: verify.then_some(sys::esp_crt_bundle_attach),
            // For the long addresses that download servers redirect to.
            buffer_size: Some(2048),
            buffer_size_tx: Some(2048),
            ..Default::default()
        })?;
        let failures = crash::failed_allocations();
        let sent = connection.initiate_request(Method::Get, &url, &[]);
        let no_memory = crash::failed_allocations() != failures;
        if sent.is_err() && no_memory && attempts < 3 {
            // TLS needs 17 KB in one piece. What others use now may be free in a moment.
            attempts += 1;
            drop(connection);
            sleep(Duration::from_secs(1));
            continue;
        }
        sent.map_err(|e| {
            let hint = if no_memory {
                ". The memory is in pieces too small for TLS. Restart the device and try again"
            } else if verify && url.starts_with("https://") {
                ". If the server is running, its certificate may be one that is not trusted, such as a self-signed one"
            } else {
                ""
            };
            anyhow::anyhow!("{}{hint}", failed(e))
        })?;
        connection.initiate_response().map_err(failed)?;
        match connection.status() {
            200 => return Ok(connection),
            301 | 302 | 303 | 307 | 308 => {
                let next = connection.header("Location").unwrap_or_default().to_owned();
                let allowed = next.starts_with("https://") || next.starts_with("http://") && url.starts_with("http://");
                anyhow::ensure!(
                    allowed,
                    "The server redirects to an address that is not accepted: {next:?}"
                );
                info!("Update: redirected to {next}");
                url = next;
            }
            status => anyhow::bail!("The server answered with status {status}"),
        }
    }
    anyhow::bail!("The server redirects too many times")
}

/// The image is written on a task of its own: erasing flash takes long and would stall the web server.
fn start(
    app: Arc<App>,
    stack: usize,
    work: impl FnOnce() -> anyhow::Result<String> + Send + 'static,
) -> Result<Outcome, String> {
    if app.updating.swap(true, Relaxed) {
        return Err("An update is already running".into());
    }
    let (done, result) = oneshot::channel();
    let task = app.clone();
    let spawned = spawn_once(c"update", stack, move || {
        // Requests that came before this one still use memory. New ones are refused.
        let started = Instant::now();
        while !http::others_done() && started.elapsed() < Duration::from_secs(10) {
            sleep(Duration::from_millis(20));
        }
        let outcome = work().map_err(|e| format!("{e:#}"));
        let unused = unsafe { sys::uxTaskGetStackHighWaterMark(std::ptr::null_mut()) };
        let memory = unsafe { sys::esp_get_minimum_free_heap_size() };
        info!("Update: {unused} of {stack} bytes of stack unused, at least {memory} bytes of memory free");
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
    Ok(result)
}

/// `next` gives the next piece of the image, and None at its end.
fn write(mut next: impl FnMut() -> anyhow::Result<Option<Bytes>>) -> anyhow::Result<String> {
    let mut start = Vec::new();
    let version = loop {
        let chunk = next()?.ok_or_else(|| anyhow::anyhow!("The file is not a firmware image"))?;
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
            let chip = u16::from_le_bytes([start[CHIP_ID_AT], start[CHIP_ID_AT + 1]]);
            anyhow::ensure!(
                u32::from(chip) == sys::CONFIG_IDF_FIRMWARE_CHIP_ID,
                "This firmware is for another chip than the {}",
                super::board::MODEL
            );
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
    while let Some(chunk) = next()? {
        update.write(&chunk)?;
    }
    // Verifies the checksum of the image, so an incomplete upload is refused here.
    update
        .finish()
        .map_err(|e| anyhow::anyhow!("The image is incomplete or damaged ({e})"))?
        .activate()?;
    Ok(version)
}
