//! Wi-Fi station with a setup access point, NTP and mDNS.

use std::{
    net::Ipv4Addr,
    sync::atomic::Ordering::Relaxed,
    thread::sleep,
    time::{Duration, Instant},
};

use anyhow::anyhow;
use esp_idf_hal::modem::Modem;
use esp_idf_svc::{
    eventloop::EspSystemEventLoop,
    ipv4,
    mdns::EspMdns,
    netif::{EspNetif, NetifConfiguration},
    ota::EspOta,
    ping::{self, EspPing},
    sntp::{EspSntp, SntpConf},
    wifi::{AccessPointConfiguration, AuthMethod, ClientConfiguration, Configuration, EspWifi, WifiDriver, WifiEvent},
};
use esp_idf_sys::{self as sys, esp};
use esp32temp::settings::{Settings, Wifi};
use log::{info, warn};

use super::{
    app::{App, uptime_s},
    board::NAME,
};

const SETUP_ADDRESS: Ipv4Addr = Ipv4Addr::new(10, 42, 42, 1);
/// Not a secret: it is in the README. It only keeps what is typed during setup from being sent in the clear.
const SETUP_PASSWORD: &str = "esp32temp";
/// A device with settings leaves the setup network by itself.
const SETUP_FOR_S: u64 = 900;
const JOIN_TIMEOUT: Duration = Duration::from_secs(20);
const PING_EVERY: Duration = Duration::from_secs(300);

pub fn run(modem: Modem<'static>, app: &App) -> anyhow::Result<()> {
    let events = EspSystemEventLoop::take()?;
    let _log = events.subscribe::<WifiEvent, _>(|event| {
        if let WifiEvent::StaDisconnected(d) = event {
            warn!("Wi-Fi: disconnected, reason {}, {} dBm", d.reason(), d.rssi());
        }
    })?;
    let settings = app.settings();
    let host = app.hostname();
    let setup = NetifConfiguration {
        ip_configuration: Some(ipv4::Configuration::Router(ipv4::RouterConfiguration {
            subnet: ipv4::Subnet {
                gateway: SETUP_ADDRESS,
                mask: ipv4::Mask(24),
            },
            dhcp_enabled: true,
            dns: None,
            secondary_dns: None,
        })),
        ..NetifConfiguration::wifi_default_router()
    };
    let station = NetifConfiguration {
        ip_configuration: Some(ipv4::Configuration::Client(client_address(&settings.wifi, &host)?)),
        ..NetifConfiguration::wifi_default_client()
    };
    let driver = WifiDriver::new(modem, events, None)?;
    let mut wifi = EspWifi::wrap_all(
        driver,
        EspNetif::new_with_conf(&station)?,
        EspNetif::new_with_conf(&setup)?,
    )?;

    let requested = app.take_setup_request();
    if requested || settings.wifi.ssid.is_empty() {
        serve_setup(&mut wifi, app)?;
        while settings.wifi.ssid.is_empty() || uptime_s() < SETUP_FOR_S {
            sleep(Duration::from_secs(1));
        }
        app.restart_in(0);
        sleep(Duration::from_secs(60));
    }
    stay_connected(&mut wifi, app, &settings, &host)
}

fn client_address(w: &Wifi, host: &str) -> anyhow::Result<ipv4::ClientConfiguration> {
    Ok(if w.address.is_empty() {
        ipv4::ClientConfiguration::DHCP(ipv4::DHCPClientSettings {
            hostname: Some(host.try_into().map_err(|_| anyhow!("hostname"))?),
        })
    } else {
        ipv4::ClientConfiguration::Fixed(ipv4::ClientSettings {
            ip: w.address.parse()?,
            subnet: ipv4::Subnet {
                gateway: w.gateway.parse()?,
                mask: ipv4::Mask(w.prefix().ok_or_else(|| anyhow!("mask"))?),
            },
            dns: Some(w.dns.parse()?),
            secondary_dns: None,
        })
    })
}

fn serve_setup(wifi: &mut EspWifi, app: &App) -> anyhow::Result<()> {
    let name = format!("esp32temp-setup-{}", app.id);
    wifi.set_configuration(&Configuration::AccessPoint(AccessPointConfiguration {
        ssid: name.as_str().try_into().map_err(|_| anyhow!("setup network name"))?,
        password: SETUP_PASSWORD.try_into().map_err(|_| anyhow!("setup password"))?,
        auth_method: AuthMethod::WPA2Personal,
        max_connections: 3,
        ..Default::default()
    }))?;
    wifi.start()?;
    app.setup.store(true, Relaxed);
    app.set_address(Some(SETUP_ADDRESS));
    info!("Wi-Fi: setup network {name}, password {SETUP_PASSWORD}, http://{SETUP_ADDRESS}/");
    keep_firmware();
    Ok(())
}

fn stay_connected(wifi: &mut EspWifi, app: &App, settings: &Settings, host: &str) -> anyhow::Result<()> {
    let mut clock = None;
    let mut mdns = None;
    let mut average = None;
    configure(wifi, &settings.wifi)?;
    loop {
        info!("Wi-Fi: joining {}", settings.wifi.ssid);
        if let Err(e) = wifi.connect() {
            warn!("Wi-Fi: cannot connect: {e}");
        }
        let started = Instant::now();
        let mut joined = false;
        let mut pinged = Instant::now();
        let mut answers = false;
        loop {
            sleep(Duration::from_millis(300));
            let up = wifi.driver().is_sta_connected().unwrap_or(false);
            let address = wifi
                .sta_netif()
                .get_ip_info()
                .ok()
                .map(|info| info.ip)
                .filter(|ip| up && !ip.is_unspecified());
            if let Ok(ap) = wifi.driver().get_ap_info() {
                // Averaged over some 10 s, and small changes left out: each is sent to every ESPHome client.
                let now = f32::from(ap.signal_strength);
                let average = average.insert(average.map_or(now, |a: f32| a + (now - a) / 32.0));
                if (*average - app.wifi_dbm.load(Relaxed) as f32).abs() >= 2.0 {
                    app.wifi_dbm.store(average.round() as i32, Relaxed);
                }
            }
            app.set_address(address);
            match address {
                Some(ip) if !joined => {
                    joined = true;
                    info!("Wi-Fi: connected, http://{ip}/");
                    keep_firmware();
                    if clock.is_none() {
                        clock = Some(start_clock(&settings.ntp)?);
                    }
                    if mdns.is_none() {
                        mdns = announce(app, settings, host)
                            .map_err(|e| warn!("mDNS is not available: {e}"))
                            .ok();
                    }
                }
                Some(_) if pinged.elapsed() > PING_EVERY => {
                    pinged = Instant::now();
                    let answered = gateway_answers(wifi.sta_netif());
                    // Some gateways never answer, so only a change counts.
                    if answers && !answered {
                        warn!("Wi-Fi: the gateway no longer answers, joining again");
                        break;
                    }
                    answers = answered;
                }
                None if joined || started.elapsed() > JOIN_TIMEOUT => break,
                _ => {}
            }
        }
        app.wifi_dbm.store(0, Relaxed);
        app.set_address(None);
        let _ = wifi.disconnect();
        sleep(Duration::from_secs(2));
    }
}

fn gateway_answers(netif: &EspNetif) -> bool {
    let result = netif.get_ip_info().and_then(|info| {
        let count = ping::Configuration {
            count: 3,
            ..Default::default()
        };
        EspPing::new(netif.get_index()).ping(info.subnet.gateway, &count)
    });
    result.is_ok_and(|summary| summary.received > 0)
}

fn configure(wifi: &mut EspWifi, w: &Wifi) -> anyhow::Result<()> {
    let mut client = ClientConfiguration {
        ssid: w.ssid.as_str().try_into().map_err(|_| anyhow!("network name"))?,
        auth_method: AuthMethod::None,
        ..Default::default()
    };
    if !w.username.is_empty() {
        client.auth_method = AuthMethod::WPA2Enterprise;
        let (user, password) = (w.username.as_bytes(), w.password.as_bytes());
        unsafe {
            esp!(sys::esp_eap_client_set_identity(user.as_ptr(), user.len() as i32))?;
            esp!(sys::esp_eap_client_set_username(user.as_ptr(), user.len() as i32))?;
            esp!(sys::esp_eap_client_set_password(
                password.as_ptr(),
                password.len() as i32
            ))?;
            esp!(sys::esp_wifi_sta_enterprise_enable())?;
        }
    } else if !w.password.is_empty() {
        client.auth_method = AuthMethod::WPA2Personal;
        client.password = w.password.as_str().try_into().map_err(|_| anyhow!("Wi-Fi password"))?;
    }
    wifi.set_configuration(&Configuration::Client(client))?;
    // esp-idf-svc says the station cannot protect management frames. Networks with WPA2 and WPA3 then time out.
    unsafe {
        let mut config = sys::wifi_config_t::default();
        esp!(sys::esp_wifi_get_config(sys::wifi_interface_t_WIFI_IF_STA, &mut config))?;
        config.sta.pmf_cfg.capable = true;
        esp!(sys::esp_wifi_set_config(sys::wifi_interface_t_WIFI_IF_STA, &mut config))?;
    }
    wifi.start()?;
    // The device has mains power, and answers faster without power saving.
    esp!(unsafe { sys::esp_wifi_set_ps(sys::wifi_ps_type_t_WIFI_PS_NONE) })?;
    Ok(())
}

fn start_clock(server: &str) -> anyhow::Result<EspSntp<'static>> {
    let mut config = SntpConf::default();
    if !server.is_empty() {
        config.servers.fill("");
        config.servers[0] = server;
    }
    Ok(EspSntp::new(&config)?)
}

fn announce(app: &App, settings: &Settings, host: &str) -> anyhow::Result<EspMdns> {
    let mut mdns = EspMdns::take()?;
    mdns.set_hostname(host)?;
    mdns.set_instance_name(host)?;
    mdns.add_service(None, "_http", "_tcp", 80, &[])?;
    if settings.esphome {
        let mac = app.mac.replace(':', "").to_lowercase();
        let friendly = format!("esp32temp {}", app.id);
        let details = [
            ("friendly_name", friendly.as_str()),
            ("version", env!("CARGO_PKG_VERSION")),
            ("mac", &mac),
            ("platform", "ESP32"),
            ("board", NAME),
            ("network", "wifi"),
        ];
        mdns.add_service(None, "_esphomelib", "_tcp", super::esphome::PORT, &details)?;
    }
    info!("mDNS: http://{host}.local/");
    Ok(mdns)
}

/// The settings page is reachable, so this image can replace itself: keep it.
fn keep_firmware() {
    if let Err(e) = EspOta::new().and_then(|mut ota| ota.mark_running_slot_valid()) {
        warn!("The running image could not be confirmed: {e}");
    }
}
