//! Web pages and the REST API, and the ESPHome API on the same runtime.

use std::{
    convert::Infallible,
    net::{Ipv4Addr, SocketAddr},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    task::{Context, Poll},
    time::Duration,
};

use axum::{
    Json, Router,
    body::{Body, Bytes, to_bytes},
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use esp_idf_svc::{hal::task::block_on, io::vfs::MountedEventfs, ota::EspOta};
use esp_idf_sys as sys;
use esp32temp::{
    registry::sensors_json,
    sensor::{Measurement, SensorId},
    settings::MAX_JSON,
    transmit::{self, MAX_AGE_MS, Sending},
};
use http_body_util::BodyExt;
use hyper::server::conn::http1;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use log::{info, warn};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{Semaphore, SemaphorePermit},
    time::{sleep, timeout},
};

use super::{
    app::{App, uptime_ms, uptime_s, utc},
    board::MODEL,
    crash, esphome, logging, update,
};

const MAX_CONNECTIONS: usize = 3;
/// Bounds buffers and sockets.
static CONNECTIONS: Semaphore = Semaphore::const_new(MAX_CONNECTIONS);
/// An update leaves too little memory to serve anything else. This reply needs hardly any.
const UPDATING: &[u8] = b"HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\n\
    Content-Length: 39\r\nRetry-After: 10\r\nConnection: close\r\n\r\n{\"error\":\"The device is being updated\"}";
/// Long enough for a firmware upload.
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(240);
/// A request is served only while there is a free block of this size. A failed allocation would restart the device.
const MEMORY_RESERVE: usize = 20 * 1024;
const LOG_READERS: u32 = 3;
const LOG_REQUEST: &[u8] = b"GET /api/v1/log HTTP/1.1\r\n";
const LOG_RESPONSE: &[u8] =
    b"HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\n\
    Connection: close\r\nTransfer-Encoding: chunked\r\n\r\n";
const LOG_EVERY: Duration = Duration::from_millis(200);
const BODY_TIMEOUT: Duration = Duration::from_secs(20);
const CSP: &str = "default-src 'self'; frame-ancestors 'none'; base-uri 'none'";

macro_rules! asset {
    ($name:literal, $mime:literal) => {
        get(|| async {
            (
                [
                    (header::CONTENT_TYPE, $mime),
                    (header::CONTENT_ENCODING, "gzip"),
                    (header::CONTENT_SECURITY_POLICY, CSP),
                    (header::CACHE_CONTROL, "no-cache"),
                ],
                include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".gz")) as &[u8],
            )
        })
    };
}

pub fn run(app: Arc<App>) -> anyhow::Result<()> {
    // Mio's poll backend needs an eventfd to wake the runtime.
    let _eventfs = MountedEventfs::mount(1)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            // The network stack exists once the Wi-Fi task has given the device an address.
            while app.address().is_none() {
                sleep(Duration::from_millis(300)).await;
            }
            if app.with_settings(|s| s.esphome) && !app.setup.load(Relaxed) {
                tokio::try_join!(serve(app.clone()), esphome::serve(app)).map(|_| ())
            } else {
                serve(app).await
            }
        })
}

async fn serve(app: Arc<App>) -> anyhow::Result<()> {
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, 80))).await?;
    info!("HTTP server listening on port 80");
    // Again, as those who read the log over the network missed the start.
    if let Some(note) = crash::before() {
        warn!("Before the restart: {note}");
    }
    let router = router(app.clone());
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(Duration::from_secs(10))
        .max_buf_size(8192)
        .keep_alive(false);
    loop {
        let permit = CONNECTIONS.acquire().await?;
        let mut stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(e) => {
                warn!("HTTP: accept failed: {e}");
                sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        if app.updating.load(Relaxed) {
            // The log needs little.
            if wants_log(&app, &mut stream).await {
                tokio::spawn(send_log(stream));
            } else {
                refuse(stream).await;
            }
            continue;
        }
        if !memory_available().await {
            warn!("HTTP: too little memory, dropping a request");
            continue;
        }
        let (http, app, router) = (http.clone(), app.clone(), router.clone());
        tokio::spawn(async move {
            if wants_log(&app, &mut stream).await {
                drop(permit);
                // The reader is gone.
                let _ = send_log(stream).await;
                return;
            }
            let connection = http.serve_connection(TokioIo::new(stream), TowerToHyperService::new(router));
            let _ = timeout(CONNECTION_TIMEOUT, connection).await;
        });
    }
}

/// Tells that an update runs. One request at a time and slowly, as many of them would leave the memory in pieces too small
/// for the upload.
async fn refuse(mut stream: TcpStream) {
    const LIMIT: Duration = Duration::from_millis(500);
    // Closing with the request unread would discard the reply.
    let _ = timeout(LIMIT, stream.read(&mut [0; 512])).await;
    let _ = timeout(LIMIT, stream.write_all(UPDATING)).await;
    drop(stream);
    sleep(Duration::from_millis(200)).await;
}

/// Whether at most one request is being served. The listener itself holds one permit.
pub fn others_done() -> bool {
    CONNECTIONS.available_permits() + 2 >= MAX_CONNECTIONS
}

/// Requests wait while this is set.
static HOLD: AtomicBool = AtomicBool::new(false);

/// Room for the MQTT client to connect. Together with web requests, its stack and TLS buffers left the memory in pieces too
/// small for hyper, which restarted the device.
pub struct Room(Option<SemaphorePermit<'static>>);

impl Room {
    /// Waits for the requests being served, and holds new ones.
    pub fn new() -> Self {
        HOLD.store(true, Relaxed);
        // The listener has one permit.
        Self(block_on(CONNECTIONS.acquire_many(MAX_CONNECTIONS as u32 - 1)).ok())
    }

    /// Lets one request at a time be served.
    pub fn share(&mut self) {
        if HOLD.swap(false, Relaxed)
            && let Some(permits) = &mut self.0
        {
            drop(permits.split(MAX_CONNECTIONS - 2));
        }
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        HOLD.store(false, Relaxed);
    }
}

/// Takes a valid request for the log from the connection. Any other is left there for the router, errors included.
///
/// The log is sent without hyper, which would hold on to 20 KB of buffers for as long as someone reads.
async fn wants_log(app: &App, stream: &mut TcpStream) -> bool {
    let mut buffer = [0; 1024];
    for _ in 0..40 {
        let Ok(length @ 1..) = stream.peek(&mut buffer).await else {
            return false;
        };
        let start = &buffer[..length.min(LOG_REQUEST.len())];
        if !LOG_REQUEST.starts_with(start) {
            return false;
        }
        if let Some(end) = buffer[..length].windows(4).position(|w| w == b"\r\n\r\n") {
            let headers = std::str::from_utf8(&buffer[..end])
                .map(authorization)
                .unwrap_or_default();
            return is_admin(app, &headers) && stream.read_exact(&mut buffer[..end + 4]).await.is_ok();
        }
        // The rest is on its way.
        sleep(Duration::from_millis(50)).await;
    }
    false
}

/// The one header of a request that matters here.
fn authorization(request: &str) -> HeaderMap {
    request
        .lines()
        .filter_map(|line| line.split_once(':'))
        .filter(|(name, _)| name.eq_ignore_ascii_case("authorization"))
        .filter_map(|(_, value)| Some((header::AUTHORIZATION, value.trim().parse().ok()?)))
        .collect()
}

/// The latest reader. The oldest of too many ends, so that a lost connection cannot keep its place.
static LOG_READER: AtomicU32 = AtomicU32::new(0);

/// Sends the lines still in memory, and then each new one.
async fn send_log(mut stream: TcpStream) -> std::io::Result<()> {
    let reader = LOG_READER.fetch_add(1, Relaxed) + 1;
    stream.write_all(LOG_RESPONSE).await?;
    let mut position = 0;
    while LOG_READER.load(Relaxed).wrapping_sub(reader) < LOG_READERS {
        let Some(text) = logging::read(&mut position, 1024) else {
            sleep(LOG_EVERY).await;
            continue;
        };
        let chunk = [format!("{:x}\r\n", text.len()).as_bytes(), &text, b"\r\n"].concat();
        timeout(BODY_TIMEOUT, stream.write_all(&chunk)).await??;
    }
    stream.write_all(b"0\r\n\r\n").await
}

/// Waits for memory if a TLS handshake or other requests use it now.
async fn memory_available() -> bool {
    for _ in 0..50 {
        let block = unsafe { sys::heap_caps_get_largest_free_block(sys::MALLOC_CAP_8BIT) } as usize;
        if block >= MEMORY_RESERVE && !HOLD.load(Relaxed) {
            return true;
        }
        sleep(Duration::from_millis(100)).await;
    }
    false
}

fn router(app: Arc<App>) -> Router {
    let page = || asset!("index.html", "text/html; charset=utf-8");
    Router::new()
        // The tabs have addresses of their own, and one page.
        .route("/", page())
        .route("/listen", page())
        .route("/transmit", page())
        .route("/settings", page())
        .route("/maintenance", page())
        .route("/app.css", asset!("app.css", "text/css; charset=utf-8"))
        .route("/app.js", asset!("app.js", "text/javascript; charset=utf-8"))
        .route("/logo.svg", asset!("logo.svg", "image/svg+xml"))
        .route("/api/v1/status", get(status))
        .route("/api/v1/sensors", get(sensors))
        .route("/api/v1/sensors/{id}", get(sensor).delete(forget))
        .route("/api/v1/heard", get(heard))
        .route("/api/v1/log", get(log))
        .route("/api/v1/receiver", post(receiver))
        .route("/api/v1/transmit", get(sending).post(send))
        .route("/api/v1/transmit/{id}", delete(stop_sending))
        .route("/api/v1/settings", get(settings).patch(change_settings))
        .route("/api/v1/settings/secrets", get(secrets))
        .route("/api/v1/firmware", post(firmware))
        .route("/api/v1/firmware/url", post(firmware_from_url))
        .route("/api/v1/restart", post(restart))
        .route("/api/v1/factory-reset", post(factory_reset))
        .fallback(|| async { Error(StatusCode::NOT_FOUND, "No such resource".into()) })
        .with_state(app)
}

struct Error(StatusCode, String);

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, no_store(json!({ "error": self.1 }))).into_response()
    }
}

type Reply = Result<Response, Error>;

fn no_store(value: Value) -> impl IntoResponse {
    ([(header::CACHE_CONTROL, "no-store")], Json(value))
}

fn ok(value: Value) -> Reply {
    Ok(no_store(value).into_response())
}

/// Sends a long JSON text piece by piece, without ever holding it in one block of memory.
struct Pieces(std::vec::IntoIter<String>);

impl hyper::body::Body for Pieces {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<hyper::body::Frame<Bytes>, Infallible>>> {
        Poll::Ready(self.0.next().map(|piece| Ok(hyper::body::Frame::data(piece.into()))))
    }
}

fn ok_pieces(pieces: Vec<String>) -> Reply {
    let headers = [
        (header::CONTENT_TYPE, "application/json"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    Ok((headers, Body::new(Pieces(pieces.into_iter()))).into_response())
}

fn token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

/// The admin token is needed, except on the setup network while none is set.
fn is_admin(app: &App, headers: &HeaderMap) -> bool {
    app.with_settings(|s| match token(headers) {
        Some(token) => s.token_valid(token),
        None => app.setup.load(Relaxed) && !s.token_set(),
    })
}

fn admin(app: &App, headers: &HeaderMap) -> Result<(), Error> {
    if is_admin(app, headers) {
        return Ok(());
    }
    let message = if !app.with_settings(|s| s.token_set()) {
        "No admin token is set. Set one from the setup network"
    } else if token(headers).is_some() {
        "The admin token is not valid"
    } else {
        "The admin token is required"
    };
    Err(Error(StatusCode::UNAUTHORIZED, message.into()))
}

/// Other web sites cannot send this content type without asking first, which this server never allows.
fn json_only(headers: &HeaderMap) -> Result<(), Error> {
    let json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if json {
        Ok(())
    } else {
        Err(Error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Send application/json".into(),
        ))
    }
}

async fn json_body(headers: &HeaderMap, body: Body) -> Result<Bytes, Error> {
    json_only(headers)?;
    match timeout(BODY_TIMEOUT, to_bytes(body, MAX_JSON)).await {
        Ok(Ok(body)) => Ok(body),
        Ok(Err(_)) => Err(Error(StatusCode::PAYLOAD_TOO_LARGE, "The request is too large".into())),
        Err(_) => Err(Error(StatusCode::REQUEST_TIMEOUT, "The request did not arrive".into())),
    }
}

async fn status(State(app): State<Arc<App>>, headers: HeaderMap) -> Reply {
    let admin = is_admin(&app, &headers);
    let slot = EspOta::new()
        .and_then(|ota| ota.get_running_slot())
        .map(|s| s.label.to_string());
    let (free, lowest, largest) = unsafe {
        (
            sys::esp_get_free_heap_size(),
            sys::esp_get_minimum_free_heap_size(),
            sys::heap_caps_get_largest_free_block(sys::MALLOC_CAP_8BIT),
        )
    };
    let settings = app.settings();
    ok(json!({
        "device": app.id,
        "chip": MODEL,
        "hostname": app.hostname(),
        "firmware": env!("CARGO_PKG_VERSION"),
        "slot": slot.ok(),
        "uptime_s": uptime_s(),
        "utc": utc(),
        "admin": admin,
        "admin_token_set": settings.token_set(),
        "setup": app.setup.load(Relaxed),
        // The page then asks only for what is needed to begin.
        "first_setup": app.setup.load(Relaxed) && settings.wifi.ssid.is_empty(),
        "updating": app.updating.load(Relaxed),
        "accept_any": settings.accept_any,
        "named": settings.sensors.len(),
        "radio": match (settings.radio, app.radio_found.load(Relaxed)) {
            (false, _) => "off",
            (true, false) => "not found",
            (true, true) if settings.transmit => "transmitting",
            (true, true) => "receiving",
        },
        "transmit": settings.transmit,
        "wired": { "gpios": app.wired_gpios(), "interval_s": settings.wired.interval_s },
        "wifi": {
            "address": app.address(),
            "rssi_dbm": Some(app.wifi_dbm.load(Relaxed)).filter(|dbm| *dbm != 0),
        },
        "mqtt": {
            "enabled": settings.mqtt.enabled,
            "tls": settings.mqtt.tls(),
            "verify": settings.mqtt.verify,
            "online": app.mqtt_online.load(Relaxed),
        },
        "esphome": { "enabled": settings.esphome, "clients": app.esphome_clients.load(Relaxed) },
        "memory": { "free": free, "lowest_free": lowest, "largest_block": largest,
            "unused_stack": super::unused_stacks().into_iter().collect::<std::collections::BTreeMap<_, _>>() },
    }))
}

async fn sensors(State(app): State<Arc<App>>) -> Reply {
    let list = app.with_registry(|r, s| r.published(s, uptime_s()));
    ok_pieces(sensors_json(&list))
}

async fn sensor(State(app): State<Arc<App>>, Path(id): Path<String>) -> Reply {
    let list = app.with_registry(|r, s| r.published(s, uptime_s()));
    match id
        .parse::<SensorId>()
        .ok()
        .and_then(|id| list.iter().find(|p| p.id == id))
    {
        Some(sensor) => ok(sensor.json()),
        None => Err(Error(StatusCode::NOT_FOUND, "No such sensor".into())),
    }
}

/// A named one would only be offline then. It is removed from the settings instead.
async fn forget(State(app): State<Arc<App>>, headers: HeaderMap, Path(id): Path<String>) -> Reply {
    admin(&app, &headers)?;
    let missing = || Error(StatusCode::NOT_FOUND, "No such sensor".into());
    let id: SensorId = id.parse().map_err(|_| missing())?;
    app.with_registry(|r, s| {
        if s.sensors.iter().any(|named| named.id.covers(id)) {
            let message = "This sensor has a name. Remove it from the names in the settings";
            return Err(Error(StatusCode::CONFLICT, message.into()));
        }
        if r.forget(id) { ok(json!({})) } else { Err(missing()) }
    })
}

#[derive(Deserialize)]
struct Since {
    #[serde(default)]
    since: u32,
}

async fn heard(State(app): State<Arc<App>>, Query(query): Query<Since>) -> Reply {
    ok_pieces(app.with_registry(|r, s| r.heard_json(s, query.since, uptime_s())))
}

/// Gets the requests that `wants_log` left: those without a valid token.
async fn log(State(app): State<Arc<App>>, headers: HeaderMap) -> Reply {
    admin(&app, &headers)?;
    Err(Error(StatusCode::BAD_REQUEST, "The request is too long".into()))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Decode,
    Raw,
    Unfiltered,
    Fsk,
    Scan,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receiver {
    mode: Mode,
}

async fn receiver(State(app): State<Arc<App>>, headers: HeaderMap, body: Body) -> Reply {
    admin(&app, &headers)?;
    let body = json_body(&headers, body).await?;
    let wanted: Receiver = serde_json::from_slice(&body).map_err(|_| {
        let message = "Send {\"mode\": \"...\"} with decode, raw, unfiltered, fsk or scan";
        Error(StatusCode::UNPROCESSABLE_ENTITY, message.into())
    })?;
    let key = match wanted.mode {
        Mode::Decode => b'd',
        Mode::Raw => b'r',
        Mode::Unfiltered => b'u',
        Mode::Fsk => b'f',
        Mode::Scan => b's',
    };
    if !app.radio_found.load(Relaxed) || app.keys.send(key).is_err() {
        return Err(Error(
            StatusCode::CONFLICT,
            "There is no receiver: the radio is off, not found or transmitting".into(),
        ));
    }
    ok(json!({}))
}

/// A value for a sensor that this device acts as.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToSend {
    id: SensorId,
    temperature: f64,
    humidity: Option<u8>,
    /// For an Auriol, whose ID does not have it.
    channel: Option<u8>,
    #[serde(default)]
    battery_low: bool,
    /// Until it is stopped, instead of for 10 minutes.
    #[serde(default)]
    keep: bool,
}

async fn send(State(app): State<Arc<App>>, headers: HeaderMap, body: Body) -> Reply {
    admin(&app, &headers)?;
    let refused = |e: String| Error(StatusCode::UNPROCESSABLE_ENTITY, e);
    let body = json_body(&headers, body).await?;
    let wanted: ToSend = serde_json::from_slice(&body).map_err(|e| refused(format!("Not a value to send: {e}")))?;
    if !app.with_settings(|s| s.radio && s.transmit) {
        return Err(Error(StatusCode::CONFLICT, "This device is not set to transmit".into()));
    }
    let measured = Measurement {
        // Limited to what the type holds. The schedule refuses what no sensor sends.
        temp_x100: (wanted.temperature * 100.0).round() as i16,
        humidity: wanted.humidity,
        battery_low: Some(wanted.battery_low),
        channel: wanted.channel,
    };
    let now_ms = uptime_ms() as i64;
    let value = transmit::Value {
        measured,
        updated_ms: now_ms,
        max_age_ms: (!wanted.keep).then_some(MAX_AGE_MS),
    };
    app.with_schedule(|s| s.set(wanted.id, value, now_ms))
        .map_err(refused)?;
    ok(json!({}))
}

async fn stop_sending(State(app): State<Arc<App>>, headers: HeaderMap, Path(id): Path<String>) -> Reply {
    admin(&app, &headers)?;
    match id.parse() {
        Ok(id) if app.with_schedule(|s| s.remove(id)) => ok(json!({})),
        _ => Err(Error(StatusCode::NOT_FOUND, "No such sensor is sent".into())),
    }
}

async fn sending(State(app): State<Arc<App>>) -> Reply {
    let now = uptime_ms() as i64;
    let relays = app.with_settings(|s| s.relays.clone());
    let list: Vec<_> = app.with_schedule(|s| {
        let value = |s: &Sending| {
            json!({
                "id": s.id,
                "topic": relays.iter().find(|r| r.id == s.id).map(|r| &r.topic),
                "temperature": s.value.measured.celsius(),
                "humidity": s.value.measured.humidity.filter(|_| s.id.has_humidity()),
                "channel": s.id.channel().or(s.value.measured.channel),
                "battery_low": s.value.measured.battery_low,
                "keep": s.value.max_age_ms.is_none(),
                "max_age_s": s.value.max_age_ms.map(|ms| ms / 1000),
                "age_s": (now - s.value.updated_ms).max(0) / 1000,
                "next_s": (s.due_ms - now).max(0) / 1000,
                "sent": s.sent,
            })
        };
        s.list().iter().map(value).collect()
    });
    // Without a value, or without one that is new enough
    let waiting: Vec<_> = relays
        .iter()
        .filter(|r| app.with_schedule(|s| s.list().iter().all(|sent| sent.id != r.id)))
        .map(|r| json!({ "id": r.id, "topic": r.topic }))
        .collect();
    ok(json!({ "sending": list, "waiting": waiting }))
}

async fn settings(State(app): State<Arc<App>>, headers: HeaderMap) -> Reply {
    admin(&app, &headers)?;
    ok(app.with_settings(|s| s.redacted()))
}

async fn secrets(State(app): State<Arc<App>>, headers: HeaderMap) -> Reply {
    admin(&app, &headers)?;
    ok(app.with_settings(|s| s.secrets()))
}

async fn change_settings(State(app): State<Arc<App>>, headers: HeaderMap, body: Body) -> Reply {
    admin(&app, &headers)?;
    let body = json_body(&headers, body).await?;
    let effect = app
        .change_settings(&body)
        .map_err(|e| Error(StatusCode::UNPROCESSABLE_ENTITY, e))?;
    ok(json!({ "restarting": effect.restart, "settings": app.with_settings(|s| s.redacted()) }))
}

async fn firmware(State(app): State<Arc<App>>, request: Request) -> Reply {
    admin(&app, request.headers())?;
    let (data, outcome) = update::upload(app).map_err(|e| Error(StatusCode::CONFLICT, e))?;
    let mut body = request.into_body();
    let mut interrupted = false;
    loop {
        match timeout(BODY_TIMEOUT, body.frame()).await {
            Ok(Some(Ok(frame))) => {
                let Ok(piece) = frame.into_data() else { continue };
                // A copy, since each piece would keep the whole read buffer it is part of.
                if data.send(Bytes::copy_from_slice(&piece)).await.is_err() {
                    break; // refused; the result says why
                }
            }
            Ok(None) => break,
            Ok(Some(Err(_))) | Err(_) => {
                interrupted = true;
                break;
            }
        }
    }
    drop(data);
    installed(outcome, interrupted).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    url: String,
    #[serde(default = "yes")]
    verify: bool,
}

fn yes() -> bool {
    true
}

async fn firmware_from_url(State(app): State<Arc<App>>, headers: HeaderMap, body: Body) -> Reply {
    admin(&app, &headers)?;
    let refused = |e: &str| Error(StatusCode::UNPROCESSABLE_ENTITY, e.into());
    let body = json_body(&headers, body).await?;
    let source: Source = serde_json::from_slice(&body).map_err(|_| refused("Send {\"url\": \"...\"}"))?;
    let url = source.url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) || url.len() > 512 {
        return Err(refused(
            "The URL must start with http:// or https:// and have at most 512 characters",
        ));
    }
    let outcome = update::download(app, url.into(), source.verify).map_err(|e| Error(StatusCode::CONFLICT, e))?;
    installed(outcome, false).await
}

async fn installed(outcome: update::Outcome, interrupted: bool) -> Reply {
    let refused = |e| Error(StatusCode::UNPROCESSABLE_ENTITY, e);
    match outcome.await {
        Ok(Ok(version)) => ok(json!({ "version": version, "restarting": true })),
        Ok(Err(e)) if !interrupted => Err(refused(e)),
        Ok(Err(e)) => Err(refused(format!("The upload was interrupted: {e}"))),
        Err(_) => Err(refused("The update task failed".into())),
    }
}

async fn restart(State(app): State<Arc<App>>, headers: HeaderMap) -> Reply {
    admin(&app, &headers)?;
    json_only(&headers)?;
    app.restart_in(1);
    ok(json!({ "restarting": true }))
}

async fn factory_reset(State(app): State<Arc<App>>, headers: HeaderMap) -> Reply {
    admin(&app, &headers)?;
    json_only(&headers)?;
    app.factory_reset()
        .map_err(|e| Error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    ok(json!({ "restarting": true }))
}
