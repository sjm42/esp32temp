# esp32auriol

A receiver for the Auriol 4-LD5210 temperature and humidity sensor, running on an ESP32-C3 with a CC1101 433 MHz radio.
Readings are available on a web page, over a REST API, by MQTT (plain or TLS 1.3) with Home Assistant discovery, and
over the ESPHome native API. It only receives. What it hears is also printed over USB serial:

```
burst: 11/11 packets match, 37 bits 0x11701E3E42 1000101110000000111100011111001000010, peak -44 dBm, 57.0 s after the previous
ACCEPTED id 0x8B ch 1 temp 24.1 C humidity 33 % battery OK button 0 trailing 0
```

## Hardware

WeAct ESP32-C3 board with 4 MB flash and a 433 MHz CC1101 module, wired as in esp32multical21:

| Pin    | Function                  |
|--------|---------------------------|
| GPIO4  | SPI SCK                   |
| GPIO5  | SPI MISO                  |
| GPIO6  | SPI MOSI                  |
| GPIO7  | SPI CS (CC1101)           |
| GPIO10 | CC1101 GDO0, received data |

GDO2 is not connected. The LED on GPIO8 is on in the setup network and flashes for each accepted reading.

The BOOT button on GPIO9: a short press restarts into the setup network with the settings kept, and holding it for 5 s
erases the settings.

## First use

1. Without Wi-Fi settings the receiver opens the network `auriol-setup-<id>`, password `auriolsetup`. Join it and open
   <http://10.42.42.1/>.
2. In Settings, set an admin token and the Wi-Fi network. Readings are open to everyone on the network; the token is
   needed for settings, updates and restarts. The web page is not encrypted, so neither is the token.
3. On the network, open `http://auriol-<id>.local/` or its address. Listen shows everything heard, and "Add this sensor"
   stores its ID. Then choose in Settings whether to accept any sensor or only the listed ones.

Settings can also be sent over USB serial as one line of JSON, in the form `PATCH /api/v1/settings` takes. No token is
needed there.

## REST API

| Request                         | Token | Purpose                                                              |
|---------------------------------|-------|----------------------------------------------------------------------|
| `GET /api/v1/status`            |       | Firmware, Wi-Fi, MQTT, ESPHome and memory                            |
| `GET /api/v1/sensors`           |       | The latest reading of each accepted sensor                           |
| `GET /api/v1/sensors/8B`        |       | One of them                                                          |
| `GET /api/v1/heard?since=<n>`   |       | The latest packets heard, accepted or not                            |
| `GET /api/v1/settings`          | yes   | Settings without secrets                                             |
| `PATCH /api/v1/settings`        | yes   | Changes what is named; the reply says whether the receiver restarts  |
| `POST /api/v1/firmware`         | yes   | An image as the raw body                                             |
| `POST /api/v1/restart`          | yes   |                                                                      |
| `POST /api/v1/factory-reset`    | yes   | Erases the settings                                                  |

Send the token as `Authorization: Bearer <token>`, and `Content-Type: application/json` with changes other than firmware.
Errors are `{"error": "..."}`.

```sh
curl -X PATCH -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
    -d '{"accept_any": false, "sensors": [{"id": "8B", "name": "Freezer"}]}' http://auriol-47b504.local/api/v1/settings
```

A sensor not heard for 10 minutes is offline.

## MQTT

All messages are retained. With the topic `auriol`:

| Topic                    | Payload                                                                          |
|--------------------------|----------------------------------------------------------------------------------|
| `auriol/status`          | `online` or `offline`: the receiver                                              |
| `auriol/8B/availability` | `online` or `offline`: the sensor                                                |
| `auriol/8B/state`        | JSON: `temperature`, `humidity`, `battery_low`, `channel`, `rssi_dbm`, `last_heard` |

`mqtts://` uses TLS 1.2 or 1.3. The broker's certificate is checked against the public certificate authorities, or against
the PEM certificate in the settings: a private CA's, or the broker's own if it is self-signed. The certificate must name
the address in the settings. "Check the broker's TLS certificate" (`mqtt.verify`) turns the check off. The connection is
then still encrypted, but anyone able to intercept it can pose as the broker and read the password.

## ESPHome

Add the ESPHome integration in Home Assistant with the receiver's address and port 6053. It is not encrypted. mDNS
finds the receiver only from its own subnet. With MQTT discovery on as well, Home Assistant shows each sensor twice.

## Build, flash, test

The `esp` Rust toolchain, `ldproxy` and `espflash` are needed. The first build downloads ESP-IDF v6.1.1.

```sh
export ESPFLASH_PORT=/dev/serial/by-id/...
./flash            # build, then write bootloader, partition table and firmware
./flash --erase    # the same, but erase the whole chip first
./test             # tests on the host, no hardware needed
./make_ota_image   # build an image for an update over the network
```

Upload that image on the Maintenance page. A damaged image, one for other firmware or an older version is refused. A new
image that restarts before it has joined the network is rolled back.

An image takes 1.80 of the 2.03 MB of a slot. RAM is the tighter limit: some 88 KB is free with MQTT over TLS, and 18 KB
at the lowest, during an update.

Dependencies follow the latest releases, except `libc`, held at 0.2.191: 0.2.192 does not build with esp-idf-sys 0.39.0.
After changing the ESP-IDF components in `Cargo.toml`, also delete `components_esp32c3.lock` and touch
`sdkconfig.defaults`, or the old versions stay in use.

## Modes

Send a single key over the USB serial port. The firmware starts in decode mode.

| Key | Mode                                                                          |
|-----|-------------------------------------------------------------------------------|
| `d` | Decode: one summary and one verdict per burst                                 |
| `r` | Raw: pulse/gap lengths in us of each burst, one line per packet, then decode  |
| `u` | Unfiltered: every span including noise, at most 400 per second                |
| `s` | Scan: peak RSSI in 36 steps over 433.05-434.79 MHz, reported every 10 s       |
| `?` | Show the mode and the keys                                                    |

Every 30 s a status line shows the edge rate, lost edges and peak RSSI. With no transmission, a peak near -78 dBm and
some 750 edges/s of noise are normal at a desk. Keep the antenna away from other electronics: moving the receiver lowered
that peak to -84 dBm or less, and weak packets (-73 dBm) then arrived nearly undamaged.

## Protocol

Found by observing one sensor and comparing with its display.

The carrier moves with the sensor's temperature: about 434.05 MHz at 24 C, and about 433.92 MHz in a freezer. The receiver
is tuned between them, at 433.95 MHz with a 325 kHz filter. That covers both, but has only been tried with the sensor in
the freezer so far. The frequency is `CENTER_HZ` in `src/device/radio.rs`; use scan mode to find it for other hardware.

Bits are sent as a pulse of about 500 us followed by a gap: 1000 us is 0, 2000 us is 1, and 4000 us ends the packet.
Each transmission repeats the packet at least 12 times. Usually 11 copies arrive, because the first one is often damaged.

| Bits | Field             | Observed                                                              |
|------|-------------------|-----------------------------------------------------------------------|
| 8    | ID                | 0x8B, unchanged after almost two minutes without batteries            |
| 1    | Battery OK        | Always 1. A low battery has not been seen                             |
| 1    | Transmit button?  | Always 0. No button found on the sensor                               |
| 2    | Channel - 1       | Matches all three switch positions                                    |
| 12   | Temperature x 10  | Matches the display. Two's complement: seen down to -17.0 in a freezer |
| 4    | Constant          | 1111                                                                  |
| 8    | Humidity in %     | Matches the display                                                   |
| 1    | Unknown           | Always 0. Not a parity bit: it stays 0 when a single other bit changes |

The interval depends on the channel: 57 s on 1, 67 s on 2 and 79 s on 3.

A reading is accepted if at least 3 packets of a burst are identical, the constant is 1111 and the humidity is at most
100 %. Packets of 36 and 37 bits are parsed; other lengths are printed as rejected.

## Code

`src/*.rs` is plain Rust with the host tests; `src/device/` needs the chip.

| File                          | Purpose                                                    |
|-------------------------------|------------------------------------------------------------|
| `src/decoder.rs`              | Pulses to readings                                         |
| `src/registry.rs`             | What was heard, and the latest reading of each sensor      |
| `src/settings.rs`             | Settings, their validation and the admin token             |
| `src/publish.rs`              | MQTT topics and Home Assistant discovery                   |
| `src/esphome.rs`              | ESPHome native API protocol                                |
| `src/device/app.rs`           | State shared by the tasks, and settings in flash           |
| `src/device/edges.rs`         | Timestamps GDO0 edges in an ESP-IDF interrupt handler      |
| `src/device/radio.rs`         | CC1101 registers, tuning and RSSI                          |
| `src/device/snooper.rs`       | Receive loop, modes and the serial console                 |
| `src/device/wifi.rs`          | Station, setup network, clock and mDNS                     |
| `src/device/http.rs`          | Web pages and REST API                                     |
| `src/device/mqtt.rs`          | MQTT sessions; `mqtt_client.rs` wraps ESP-IDF's client     |
| `src/device/esphome.rs`       | ESPHome connections                                        |
| `src/device/update.rs`        | Firmware updates over the network                          |
| `src/device/panel.rs`         | LED and BOOT button                                        |
| `web/`                        | The web page, compressed into the firmware                 |
