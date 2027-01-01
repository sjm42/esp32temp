# Changelog

What changed in each version, the newest first. It was put together from the commits: their messages, and for the older ones, which
say little, the changes themselves. `git show <hash>` has the details, and from 3.0 on also what was tested on which board.

Dependencies were updated almost daily, in some 730 commits that are not listed. A date is that of the commit that set the version.

## Unreleased

- `libc` is no longer held back: esp-idf-sys 0.39.1 builds with its latest release

## 3.3.1 - 2027-01-01

- Dependencies updated (`4631235`, `463f2ee`)

## 3.3.0 - 2026-12-30

**Added**

- Sensors without a name can be forgotten, with a button on the Overview or `DELETE /api/v1/sensors/<id>`. Their MQTT topics and
  Home Assistant entities go too, until they are heard again (`24fd7aa`)
- Tables of contents in the documents (`2999ec0`)

**Fixed**

- After a restart, sensors without a name stayed on the broker for good, as online if they were then. The device now asks the
  broker for them and shows them as offline. If only named sensors are accepted, it removes them (`24fd7aa`)
- Transmitter: when two sensors were due at once, receivers took them for one and lost the other. It now pauses for 400 ms after each
  transmission (`324af41`)

## 3.2.0 - 2026-12-30

**Added**

- Transmitter: instead of receiving, a device with a CC1101 can act as up to four wireless sensors, so that a shop display shows any
  temperature. Values come from the new Transmit page or `POST /api/v1/transmit` (`12fdb1e`), or from MQTT topics (`9fa5cdf`)
- It sends with all seven protocols that are received (`82be333`)
- It keeps its values and rhythm over a restart or an update, so that displays do not lose it. A power cut clears them (`a7d0bf9`)
- The humidity of the Clas Ohlson 36-6726. It is always used from channels 2 and 3, and from channel 1 if Humidity is ticked in
  Settings, as a 36-6720 sends a wrong one there (`0c3cd96`)
- Which displays show which protocol (`f06de52`, `e395a21`)

**Changed**

- Bresser sensors on channels 2 and 3 get a humidity entity in Home Assistant (`0c3cd96`)

**Fixed**

- Once in 256 times a Bresser was taken for a GT-WT-03 that does not exist (`591c954`)
- A weak sensor could be shown with the signal strength of a strong one heard just before (`8a3a124`)

## 3.1.1 - 2026-12-28

**Changed**

- The admin token field in Settings stays empty and is only for a new token. It looked as if the device could show the stored one, of
  which it has only a hash (`6835450`)

## 3.1.0 - 2026-12-28

**Updating from 3.0:** the settings are kept, but sensors with a name get new MQTT topics and new entities in Home Assistant. Change
your automations and dashboards to the new ones.

**Added: sensors**

- Rubicson: Suomen Lämpömittari 7351 (`b4ce086`), MTX 86-01355 (`bf12c2d`), Bright 021295 (`4648911`) and Horisont 193002 (`e6c8aba`)
- Prologue: Biltema 84-0820 (`9bd2233`) and 84-0871 (`ee1d9bf`)
- GT-WT-03: Biltema 84-0807 (`da1837c`)
- Emax: Horisont 193006, which sends FSK. The radio switches to it and back by itself (`8934e2b`)
- Nexus: Clas Ohlson 36-9236 (`95333d6`)
- Bresser 3CH: Clas Ohlson 36-6720 (`732ee02`)
- IDs such as `prologue-1-XX` stand for whichever sensor is on that channel (`9bd2233`), and `rubicson-XX` for the latest Rubicson
  that is not listed itself (`bf12c2d`)

**Added: everything else**

- "Replace a sensor…" on the Listen page: another sensor takes over the name, the topics and the history (`3c5b2b6`)
- The log over the network with `GET /api/v1/log` and `./monitor`, with date and time on every line (`570d0e8`)
- The first setup asks only for the Wi-Fi network and an admin token. An eye button shows the stored passwords (`79c7034`)
- The Listen page shows names and times, and can be paused (`e56fd3b`)
- The certificate check of firmware downloads can be turned off, for self-signed servers (`9e1468d`)
- After a crash the log tells the reason (`94432a8`, `6ccfc54`)
- A 3D-printed case (`8281a8e`)
- A document of the [supported hardware](docs/supported-hardware.md), with pictures, prices, and the results of a night in a freezer
  (`b4ce086`, `dee3d7d`, `656b7f9`)

**Changed**

- MQTT topics, Home Assistant entities and ESPHome object IDs follow the name of a sensor instead of its ID, for wired ones too. The
  old topics are removed from the broker. Names have to differ (`3c5b2b6`)
- The admin token needs 8 characters instead of 16 (`79c7034`)

**Fixed**

- Web pages that were open during an update could restart the device (`94432a8`)
- The Listen page restarted the device once its list was full (`c8dfee5`)
- Firmware downloads over HTTPS ran out of memory (`9e1468d`)
- With about six or more sensors and Home Assistant discovery, MQTT connected again and again. A broker that restarted under load could
  make the device restart (`6ccfc54`)
- Log output could crash the firmware if the USB port could not be written to (`570d0e8`)

## 3.0.0 - 2026-12-25

A new firmware (`b361c75`, `d859adc`). It joins the wired sensors of version 2 with esp32auriol, a separate project whose versions 0.1
and 0.2 are of the same day.

**Updating from version 1 or 2:** flash over USB with `./flash c3 --erase` once. The partition table and the settings are different.
Wired sensors without a name have the MQTT topics and ESPHome IDs of version 2.

**Added**

- Auriol 4-LD5210 wireless temperature and humidity sensors, received with a CC1101 433 MHz radio (`93c0c75`), also when the signal is
  weak (`c3c598f`)
- MQTT with Home Assistant discovery, and over TLS up to 1.3 with public, private or self-signed certificates (`da572b4`)
- An admin token for settings, updates and restarts. Readings are open (`da572b4`)
- Updates by uploading an image, or from a URL, HTTPS included. A new image that restarts before it has joined the network is rolled
  back (`da572b4`, `d859adc`)
- Names for sensors, and a choice between any wireless sensor and only the named ones (`da572b4`)

**Changed**

- A new web page, and a REST API under `/api/v1/`. The old addresses, such as `/temp`, `/config` and `/fw`, are gone (`da572b4`)
- Wired sensors are found when they are connected, without a restart (`d859adc`)
- The network for the setup is called `esp32temp-setup-<id>` and has a password (`da572b4`)
- One set of scripts for both boards: `./flash c3`, `./make_ota_image wroom32` and so on (`d859adc`)
- ESP-IDF 6.1.1

## 2.2.1 - 2026-10-13

`5c2ac43`

**Added**

- Details of the firmware slots and the bootloader on the web page
- Host tests, and a check that an image fits its slot
- A diagnostic image to test whether the bootloader can roll back

**Changed**

- Settings are checked before they are saved. The storage for them has 512 bytes instead of 256
- Without an answer from the time server, the device waits for it instead of restarting, and the web page works meanwhile
- At most four ESPHome clients, with time limits for idle and slow ones
- ESP-IDF 6.1

**Fixed**

- Errors that used to crash the firmware are reported or logged instead
- A sensor that fails no longer keeps the others from being read, and its old reading is not shown any more
- An update that is cut off, too large or invalid is refused, and the running firmware stays. Two at once are refused too
- After a new connection the IP address and gateway are updated. A failed ping no longer restarts the device if the network changed
  meanwhile

## 2.2.0 - 2026-10-13

- Clippy denies panic, unwrap and expect (`ff5b66e`)
- Firmware downloads only over HTTP, no longer over HTTPS (`900a028`)
- Built with the `esp` toolchain for both boards (`e6e4ed3`)

## 2.1.2 to 2.1.5 - 2026-04-26 to 2026-08-29

- Dependencies and documents only (`ddeb597`, `db6ee17`, `94488b4`, `0e74bae`)

## 2.1.1 - 2026-04-03

- The web page and `GET /sensors` list the sensors found at the start (`488c751`)

## 2.1.0 - 2026-04-03

`ecc4f25`

**Added**

- Setup network: without Wi-Fi settings, or after a short press of the button, the device opens the network `esp32temp` for the
  settings, at 10.42.42.1
- The LED blinks while the button is held for a factory reset

**Changed**

- The 1-Wire bus is timed by the RMT hardware of the chip, with Espressif's driver, instead of by software delays
- On the ESP32-C3, GPIO8 is for the LED and no longer for sensors

## 2.0.1 - 2026-03-28

- ESP-IDF 5.5.4 (`d098493`)

## 2.0.0 - 2026-03-21

`1be6405`

**Added**

- ESPHome native API on port 6053, so that Home Assistant can read the sensors without a broker
- Firmware downloads over HTTPS

**Changed**

- The web server is always on port 80. The setting for it is gone
- The files of the web page are compressed

## 1.9.2 - 2026-03-21

- Wi-Fi power saving is off (`0b78e4c`)

## 1.9.1 - 2026-03-15

- ESP-IDF 5.5.3 (`a5d920e`)

## 1.9.0 - 2026-02-22

- A new look for the web page, which also shows whether saving or an update worked (`4222b47`)
- The features for the boards are called `esp32-c3` and `esp-wroom-32`, each with scripts of its own to flash and to build an image
  (`4222b47`)
- On the ESP-WROOM-32 the reset button is on GPIO0 (`4222b47`)

## 1.8.4 - 2026-02-16

- A longer README, and ESP-IDF 5.4.3 (`f9b6874`)

## 1.8.1 to 1.8.3 - 2025-10-21 to 2025-10-25

- The web page shows the temperatures and refreshes them by itself (`1d74999`)
- `GET /read` is now `GET /temp`, and also tells the time of the readings and the uptime (`445084d`)
- The device calls itself `esp32temp-<MAC>` again, and not `esp32clock-<MAC>` as in 1.8.0 (`445084d`)

## 1.8.0 - 2025-10-20

`f4f26ed`

**Added**

- Firmware updates over the network, from an HTTP URL, with two slots in flash
- Wi-Fi networks with WPA2 Enterprise

**Changed**

- `/conf` is now `/config`, and `/reset_conf` is `/reset_config`
- ESP-IDF 5.4.2

## 1.7.3 - 2024-09-22

- Pings the gateway every 5 minutes, and restarts if it does not answer (`c2c619b`)
- Uptime on the web page, with `GET /uptime` and over MQTT (`ed814c9`)
- Holding the button resets the settings (`ed814c9`)

## 1.7.2 - 2024-09-12

- Small changes to the web page's script (`96c7c0f`)

## 1.6.0 - 2024-09-10

`f7e1bd9`

**Added**

- A web page for the settings
- DNS servers in the settings
- The time from the network. Without it, or without Wi-Fi, the device restarts after a minute

**Changed**

- MQTT messages are sent right after each reading, instead of at an interval of their own
- The internal pull-ups of the 1-Wire pins are on
- Built for the ESP32-C3 by default, with ESP-IDF 5.3

## 1.5.4 and 1.5.5 - 2024-03-04

- Built for the ESP32 by default (`d6a1196`)
- The README tells how to build (`03ccf05`)

## 1.5.1 to 1.5.3 - 2024-02-10 to 2024-02-11

- Restarts if the main program ever ends (`10c5039`)
- Handles a lost MQTT connection better (`26348ab`)

## 1.5.0 - 2024-02-05

- Fixed temperatures below zero, with own versions of the sensor libraries (`258235e`)

## 1.4.0 - 2024-02-05

`04cc46d`

- Each sensor has an MQTT topic of its own
- The device's MQTT client ID includes its MAC address

## 1.3.1 - 2024-01-31

- MQTT works: 1.3.0 did not send anything yet, as its client needed too much memory (`ee84fe0`)

## 1.3.0 - 2024-01-30

`b899092`

- Settings for MQTT and for a fixed IP address
- `GET /reset_conf` restores the default settings
- Settings are kept in the NVS partition, with a checksum

## 1.1.1 - 2024-01-28

`4bd7aaf`

- Settings are kept in flash, and can be read and changed with `/conf`
- After several starts without Wi-Fi, the settings are reset

## 1.0.0 and 1.0.1 - 2024-01-26

- The sensors are read in the background, with retries. `GET /read` gives the latest values at once (`3d595f0`)
- Supports the ESP32-C3 besides the ESP32 (`d869f88`)
- Several sensors on each pin (`25909c1`)

## 0.0.1 - 2024-01-22

- The first working version: DS18B20 sensors read over HTTP with `GET /read` (`9aff097`)
