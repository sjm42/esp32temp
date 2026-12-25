//! TCP server for the ESPHome native API.

use std::{
    sync::{Arc, atomic::Ordering::Relaxed},
    time::Duration,
};

use esp32auriol::esphome::Session;
use log::{info, warn};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{Instant, sleep, timeout},
};

use super::app::App;

pub const PORT: u16 = 6053;
const MAX_CLIENTS: u32 = 3;
/// Clients send a ping at least this often, or they are gone.
const SILENCE: Duration = Duration::from_secs(150);

pub async fn serve(app: Arc<App>) -> anyhow::Result<()> {
    let listener = TcpListener::bind(("0.0.0.0", PORT)).await?;
    info!("ESPHome API listening on port {PORT}");
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(connection) => connection,
            Err(e) => {
                warn!("ESPHome: accept failed: {e}");
                sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        if app.esphome_clients.load(Relaxed) >= MAX_CLIENTS {
            warn!("ESPHome: too many clients, refusing {peer}");
            continue;
        }
        app.esphome_clients.fetch_add(1, Relaxed);
        info!("ESPHome: {peer} connected");
        let app = app.clone();
        tokio::spawn(async move {
            let end = client(&app, stream).await;
            app.esphome_clients.fetch_sub(1, Relaxed);
            match end {
                Ok(reason) => info!("ESPHome: {peer} disconnected: {reason}"),
                Err(e) => info!("ESPHome: {peer} disconnected: {e}"),
            }
        });
    }
}

async fn client(app: &App, mut stream: TcpStream) -> anyhow::Result<&'static str> {
    let mut session = Session::default();
    let mut input = [0; 256];
    let mut heard = Instant::now();
    loop {
        let mut output = Vec::new();
        match timeout(Duration::from_secs(1), stream.read(&mut input)).await {
            Ok(Ok(0)) => return Ok("closed by the client"),
            Ok(Ok(n)) => {
                heard = Instant::now();
                if let Err(e) = session.receive(&input[..n], &app.view(), &mut output) {
                    return Ok(e.0);
                }
            }
            Ok(Err(e)) => return Err(e.into()),
            Err(_) if heard.elapsed() > SILENCE => return Ok("silent"),
            Err(_) => session.update(&app.view(), &mut output),
        }
        if !output.is_empty() {
            timeout(Duration::from_secs(10), stream.write_all(&output)).await??;
        }
        if session.closing() {
            let _ = stream.shutdown().await;
            return Ok("done");
        }
    }
}
