# esp32temp

Firmware for an ESP32-C3 that reads wired and cheap wireless temperature sensors, and passes them on to Home Assistant and
others. It can also act as such wireless sensors for shop displays. It builds for the ESP32 too, but has not been tested on one
yet.

<a href="docs/overview.png"><img src="docs/overview.png" width="600" alt="The Overview page with a freezer and a fridge"></a>

## Contents

- [Features](#features)
- [Supported sensors](#supported-sensors)
- [Case](#case)
- [Hardware](#hardware)
- [First use](#first-use)
- [Adding sensors](#adding-sensors)
  - [Replacing a sensor](#replacing-a-sensor)
  - [IDs](#ids)
- [Transmitting](#transmitting)
  - [Values from MQTT](#values-from-mqtt)
  - [Displays](#displays)
- [REST API](#rest-api)
- [MQTT](#mqtt)
- [ESPHome](#esphome)
- [Build, flash, test](#build-flash-test)
- [Log](#log)
- [Radio modes](#radio-modes)
- Protocols: [Auriol](#auriol-4-ld5210-protocol), [Bresser](#bresser-protocol), [Emax](#emax-protocol),
  [GT-WT-03](#gt-wt-03-protocol), [Nexus](#nexus-protocol), [Prologue](#prologue-protocol), [Rubicson](#rubicson-protocol)
- [Code](#code)

Another document has the [supported hardware](docs/supported-hardware.md), with pictures and prices. The
[changelog](CHANGELOG.md) tells what each version changed, and what to do when updating.

## Features

**Sensors**

- Wired DS18B20 sensors on any free pin, found by themselves
- Wireless 433 MHz temperature and humidity sensors of [seven protocols](#supported-sensors), all received at the same time with
  one CC1101 radio
- Either kind works without the other
- Temperature, and what else the sensor sends: humidity, battery state, channel. Signal strength and time last heard are added
- Up to 24 named sensors. Their names, MQTT topics and history outlast a battery change, and even
  [another model in the same place](#replacing-a-sensor)
- Your own sensors only, or every one that is heard

**Transmitter**

- Instead of receiving, a device can [act as wireless sensors](#transmitting), so that a cheap shop display shows any temperature
  you like: from an MQTT topic, the web page or the REST API
- The same seven protocols, each with the timing of the real sensors, up to four sensors at a time

**Connections**

- [MQTT](#mqtt), plain or over TLS 1.2 and 1.3, with public, private or self-signed certificates
- Home Assistant discovery over MQTT: sensors appear by themselves
- [ESPHome](#esphome) native API: the ESPHome integration of Home Assistant works without a broker
- [REST API](#rest-api) in JSON, for readings, settings and updates

**Web page**

- Overview of all sensors, for computers and phones
- Listen: everything the radio hears, live. Buttons there [add a sensor](#adding-sensors) or
  [replace one](#replacing-a-sensor)
- All settings, protected by an admin token. Nothing has to be compiled in

**Operation**

- [First use](#first-use) without cables: the device opens a Wi-Fi network of its own for the settings
- Wi-Fi with WPA2 or WPA2 Enterprise, or without a password (not tried yet), DHCP or a fixed address, and a `.local` name (mDNS)
- [Firmware updates](#build-flash-test) over the network, uploaded or downloaded by HTTP or HTTPS. A version that does not start
  is rolled back
- [Log](#log) over the network or USB, with the reason of the last crash
- Joins the Wi-Fi again by itself when the connection is lost
- A button for the setup network and for erasing the settings, and an LED that flashes for each reading
- [Radio modes](#radio-modes) for studying unknown sensors: raw pulses, FSK and a frequency scan
- A 3D-printed [case](#case)

Version 3 joins two projects: esp32temp 2 for the wired sensors, and esp32auriol for the radio and everything else.

## Supported sensors

- **DS18B20** 1-Wire sensors on any free pin
- **Auriol 4-LD5210** temperature and humidity sensors, received with a CC1101 433 MHz radio
- **Bresser 3CH** compatible temperature sensors, such as Clas Ohlson 36-6720, and 36-6726 with humidity too, with the same
  radio
- **Emax** compatible temperature and humidity sensors, such as Horisont 193006 (Rusta), with the same radio although they
  use FSK
- **Globaltronics GT-WT-03** compatible temperature and humidity sensors, such as Biltema 84-0807, with the same radio
- **Nexus** compatible temperature and humidity sensors, such as Clas Ohlson 36-9236, with the same radio
- **Prologue** compatible temperature and humidity sensors, such as Biltema 84-0820 and 84-0871, with the same radio
- **Rubicson** compatible temperature sensors, such as Bright 021295 (Jula), Horisont 193002 (Rusta),
  MTX Basic 86-01355 (Motonet) and Suomen Lämpömittari 7351, with the same radio

The devices, with pictures, are in [Supported hardware](docs/supported-hardware.md), and so are
[which ones to choose](docs/supported-hardware.md#using-several-sensors) if you want several, and
[prices with links to shops](docs/supported-hardware.md#prices-and-shops).

## Case

A 3D-printed case for the ESP32-C3 board and the radio is in [case](case): the [base](case/Base.stl) and the [lid](case/Lid.stl)
to print, and the [design](case/esp32temp_case_v9.mitcad) for Mitcad. The two parts snap together. Turn the
lid over for printing, so that its flat outside is down.

| <a href="case/in-use.jpg"><img src="case/in-use.jpg" width="150" alt="The device in its case, with an antenna"></a> | <a href="case/closed.jpg"><img src="case/closed.jpg" width="300" alt="The closed case"></a> | <a href="case/open.jpg"><img src="case/open.jpg" width="300" alt="Base and lid from the inside"></a> |
| :---: | :---: | :---: |
| In use, with the board, radio and antenna | Closed, with the openings for USB and two sensor cables | Base and lid from the inside |

The first picture is a photo, the others are rendered from the STL files.

## Hardware

The device was built and tested with these parts, and the [case](case) is made for the board and the radio:

| Part | Description |
| --- | --- |
| [WeAct ESP32C3 development board](https://www.aliexpress.com/item/1005004960064227.html) | ESP32-C3FH4 with 4 MB flash and 400 kB RAM, Wi-Fi antenna on the board, USB-C, BOOT and EN buttons. [Data from the maker](https://github.com/WeActStudio/WeActStudio.ESP32C3CoreBoard) |
| [CC1101 wireless module with SMA antenna, 433 MHz](https://www.aliexpress.com/item/1005004333776584.html) | Receives the wireless sensors, or [acts as them](#transmitting). 2x4 pin header, SMA socket and a 433 MHz antenna. Runs on 3.3 V, not 5 V |
| DS18B20 and a 4.7 kOhm resistor | For wired sensors, if any |

The links are to the products that were bought, not advertisements. Any other ESP32-C3 or ESP32 board needs 4 MB flash too. It
is connected like this:

| Function                  | ESP32-C3 (WeAct) | ESP-WROOM-32 (not tested yet) |
|---------------------------|------------------|-------------------------------|
| Radio: SPI SCK            | GPIO4            | GPIO18                        |
| Radio: SPI MISO           | GPIO5            | GPIO19                        |
| Radio: SPI MOSI           | GPIO6            | GPIO23                        |
| Radio: SPI CS             | GPIO7            | GPIO5                         |
| Radio: GDO0, received data | GPIO10          | GPIO4                         |
| DS18B20                   | GPIO0-3          | GPIO21, 22, 25-27, 32, 33     |
| DS18B20, only without a radio | GPIO4-7, 10  | GPIO4, 18, 19, 23             |
| Button                    | GPIO9 (BOOT)     | GPIO0 (BOOT)                  |
| LED                       | GPIO8, on when low | GPIO2, on when high         |

The radio is a 433 MHz CC1101 module wired as in esp32multical21; its GDO2 is not connected. **Without one, turn the radio
off in the settings**: until then its pins are driven as an SPI bus and are not searched for DS18B20 sensors.

Connect 4.7 kOhm from the data wire to 3.3 V, as the DS18B20 requires. The pin's internal pull-up is on too, but is weak.
Sensors are found when they are connected, without a restart.

The LED is on in the setup network and flashes for each reading.

A short press of the button restarts into the setup network with the settings kept. Holding it for 5 s erases the settings.

## First use

1. Without Wi-Fi settings the device opens the network `esp32temp-setup-<id>`, password `esp32temp`. Join it and open
   <http://10.42.42.1/>.
2. Enter your Wi-Fi network and its password, and choose an admin token of at least 8 characters. WPA2 Enterprise and a fixed
   address are in the fold-out, and the rest under "Show all settings". Readings are open to everyone on the network; the
   token is needed for settings, updates and restarts.
3. On your network, open `http://esp32temp-<id>.local/` or its address, and [add your sensors](#adding-sensors). Without a
   radio, turn it off in Settings.

If the page does not open there, the Wi-Fi password may be wrong. Press the button to open the setup network again. It then
shows all settings and needs the admin token.

**The Wi-Fi and MQTT passwords** are shown as dots, and the eye button shows them. The page fetches them only when it is
pressed, because nothing the web page sends is encrypted, the admin token included.

**The admin token** cannot be shown, as the device stores only a SHA-256 hash of it. Its field in Settings is for a new one, and
the eye button shows what you type there. Left empty, the token stays the same.

Settings can also be sent over USB serial as one line of JSON, in the form `PATCH /api/v1/settings` takes. No token is
needed there.

If `WIFI_SSID` and `WIFI_PASS` are set in the environment of the build, a device without settings joins that network. Such
an image contains the password. To set the admin token on the device, use the setup network (press the button) or USB.

## Adding sensors

Accepted sensors are on the Overview, and go to MQTT and ESPHome too. A new device accepts every wireless sensor it hears,
those of the neighbours included.

<a href="docs/overview-any.png"><img src="docs/overview-any.png" width="600" alt="The Overview page with six sensors without names"></a>

Here nothing has been named yet, so the sensors are shown by their IDs. Auriol 5A and Rubicson FF are not real sensors, but another
esp32temp that [sends](#transmitting) the temperature of the freezer.

To have only your own:

1. Unlock the page with the admin token.
2. Put the batteries into one sensor, and set its channel if it has a switch.
3. Open Listen and find the sensor there. The latest transmission is at the top, and most sensors send about once a minute.
   **Pause** keeps the list still.
4. Press the button under it and give the sensor a name:
   - **Add this ID only** if the sensor has a permanent ID.
   - **Add whichever is on channel 1**, or **whichever of this type is on**, if its ID changes with the batteries.
   - **Add this sensor** if there is no choice.
5. Do the same with the next one. At the end, choose "Accept only the sensors named below" in Settings, and save.

[Using several sensors](docs/supported-hardware.md#using-several-sensors) tells which sensors have a permanent ID or a channel
switch. Names are changed, and sensors removed, under Names in Settings. The Overview has the sensors in the order of that list.
Up to 24 can be named, and adding them needs no restart. [MQTT topics](#mqtt) follow the names, so each has to be different.

<a href="docs/listen.png"><img src="docs/listen.png" width="600" alt="The Listen page with sensors that have not been added yet"></a>

Here no sensor has been added yet. The buttons are under the latest packet of each sensor, and older ones have none. A sensor that
has been added is shown with its name and without these buttons, and the others then get **Replace a sensor…** too. A few packets
that are "Not accepted" are normal, mostly when the signal is weak.

**To tell which sensor is which,** add them one at a time, before the next one has batteries. If they are all running already:

- Compare the temperature and humidity with the sensor's display.
- "Unverified" after the humidity of a Bresser means that some of those on channel 1 send a wrong one. If yours has a channel
  switch, move it to channel 2 or 3, where the humidity is always used. Otherwise see if it rises when you breathe on the
  sensor, and tick **Humidity** next to its name in Settings. Without that it is not passed on.
- Hold it in your hand or breathe on it, and see which temperature rises.
- Press TX, if it has that button. It sends at once, and Listen shows "button".
- Move it to another channel, if it has a switch.

**For a good signal,** hang or stand the sensors upright, as their mounting holes are meant for, with the board's antenna
upright too. One that was not upright was received over 20 dB weaker. Listen and the Overview show the signal in dBm, and the
closer to zero, the better. Around -80 only about half of the transmissions get through.

**If sensors with a strong signal are missed,** try another USB cable and power supply. With its first ones, one board heard almost
nothing of a sensor that the board beside it always heard. With others it heard everything.

**Wired sensors** are found by themselves and always accepted. With several, warm one with your fingers to see which it is, and
name it in Settings with the ID from the Overview.

### Replacing a sensor

When a sensor has another ID after a battery change, or another one takes its place:

1. Open Listen, find the new one, and press **Replace a sensor…** under it.
2. Choose the sensor that it replaces. The one silent for the longest time is suggested.

The new one takes over the name, and with it the MQTT topic and the entities and history in Home Assistant. It can be of any
model. If it does not measure humidity, only that entity is removed. For a Bresser on channel 1, tick Humidity again. For a wired
sensor, change the ID under Names in Settings and keep the name.

### IDs

The ID of a wired sensor is the 16 hex digits of its ROM code, starting with 28. That of a wireless one is its model and what it
sends, together with its channel if that matters. `XX` stands for any ID, so that a sensor stays the same one when its ID changes:

| Protocol  | Written as      | With any ID     | After a battery change |
|-----------|-----------------|-----------------|------------------------|
| Auriol    | `auriol-8B`     | -               | Stays the same         |
| Bresser   | `bresser-1-47`  | `bresser-1-XX`  | Stays the same         |
| Emax      | `emax-1-47B`    | `emax-1-XX`     | Changes                |
| GT-WT-03  | `gtwt03-1-59`   | `gtwt03-1-XX`   | Stays the same         |
| Nexus     | `nexus-1-2C`    | `nexus-1-XX`    | Changes                |
| Prologue  | `prologue-1-96` | `prologue-1-XX` | Often changes          |
| Rubicson  | `rubicson-FB`   | `rubicson-XX`   | Changes                |

- **With a channel,** as in `prologue-1-XX`, it is whichever Prologue sensor is on channel 1. Give each of your sensors its own
  channel. Moving a sensor to another channel changes its ID here.
- **`rubicson-XX`** has no channel, as those sensors have no switch. It is the latest one heard that is not listed itself. That
  serves one sensor well. With two, list the other as `rubicson-0A`, and [replace it](#replacing-a-sensor) after a battery change.
- **A neighbour's sensor** on the same channel, or any Rubicson one, would be taken for yours. Except for Emax, there are only
  256 different IDs, so even a permanent one can be the same by chance.

## Transmitting

Experimental: the same hardware can act as wireless sensors, for the display of a bought set or for another esp32temp. A device
either receives or transmits. Turn on "Transmit instead of receiving" in Settings, or send `{"transmit": true}` as a setting.

<a href="docs/transmitting.jpg"><img src="docs/transmitting.jpg" width="600" alt="Two displays with the outdoor temperature 12.3 °C from an ESP32"></a>

*A Clas Ohlson 36-6720 and a Suomen Lämpömittari 7350, both with the outdoor temperature sent by an ESP32-C3.*

It can act as any wireless sensor that it can receive:

| ID              | Interval on channels 1, 2 and 3 | Displays that show it                                 |
|-----------------|---------------------------------|-------------------------------------------------------|
| `auriol-5A`     | 57, 67, 79 s                    | Auriol 4-LD5210, with humidity                        |
| `bresser-1-5A`  | 114, 134, 158 s                 | Clas Ohlson 36-6720, but not Suomen Lämpömittari 7350 |
| `emax-1-5A3`    | 69, 73, 77 s                    | Not tried. 73 s is a guess                            |
| `gtwt03-1-5A`   | 57, 67, 79 s                    | Not tried                                             |
| `nexus-1-5A`    | 57, 67, 79 s                    | Auriol 4-LD5210, Clas Ohlson 36-6720                  |
| `prologue-1-5A` | 50, 53, 56 s                    | Not tried                                             |
| `rubicson-5A`   | 57 s, always on channel 1       | Clas Ohlson 36-6720, Suomen Lämpömittari 7350         |

All of them arrive at another esp32temp, and are bit for bit what the real sensors were recorded to send. The ID of an Auriol does
not have its channel, so it is given as `"channel": 2`.

<a href="docs/transmit.png"><img src="docs/transmit.png" width="600" alt="The Transmit page, sending a freezer's temperature as two sensors"></a>

Here the reading of one freezer comes from an MQTT topic and is sent as two sensors, for displays of two kinds.

Values come from [MQTT topics](#values-from-mqtt), from the Transmit page, which takes the place of Listen, or over the REST API:

```sh
curl -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
    -d '{"id": "rubicson-5A", "temperature": 21.5}' http://esp32temp-47b504.local/api/v1/transmit
```

A new sensor is sent at once and then as often as the real one, with the latest value. `"humidity": 45` and `"battery_low": true`
can be added. Up to 4 sensors can be sent, each with an ID that no real sensor nearby has.

**A value older than 10 minutes is not sent any more,** so that a display cannot show it for good. For MQTT topics the time can be
changed. One from the Transmit page, or with `"keep": true`, is sent until it is stopped.

**Values survive a restart and an update, but not a power cut or the reset button.** They go on in the same rhythm, from memory that
a restart does not clear. Nothing is written to flash for it.

### Values from MQTT

This way a shop display can show the reading of any sensor that another esp32temp, or anything else, publishes. List the topics in
Settings, or with the REST API:

```json
{"relays": [{"topic": "esp32temp/freezer", "id": "rubicson-5A", "max_age_min": 10}]}
```

The broker is the one that the device publishes to, so MQTT has to be on. If both devices are an esp32temp, give each its own
topic, such as `esp32temp` and `esp32temp-dev`. A message is a plain number, or JSON with `temperature` and maybe `humidity`,
`battery_low` and `last_heard`, as in [MQTT](#mqtt). After `max_age_min` without a new value the sensor is not sent any more.
Raise it for sources that publish only what has changed.

A message that the broker had stored is used only if its `last_heard` tells how old it is. Without that, the next one is waited for.

### Displays

**To pair a display,** take the batteries out of its own sensor, so that it cannot choose that one. Then take those of the display
out for a moment, and put them back shortly before the next transmission. The Transmit page shows when it is due. The two displays
in the picture followed each new value and the battery state. The Clas Ohlson shows -50.0 to 70.0 °C, which is all that can be
sent, and the Suomen Lämpömittari -40.0 to 70.0 °C. Below that they show LL.L, above it HH.H.

**A display may accept other protocols than that of its own sensor.** The sensor of the Clas Ohlson uses the
[Bresser protocol](#bresser-protocol), which sends every reading as a Nexus too, and that part is enough for the display. The Auriol
went on with a Nexus of the same ID and channel in the place of an Auriol.

**Displays listen only when the next transmission is due,** counted from the last one they received. The Clas Ohlson followed one
that came up to 1.3 s early or 0.7 s late, but not 1.6 s early or 1.0 s late. For the Suomen Lämpömittari it was 0.8 s early or
0.4 s late, but not 1.0 s early or 0.7 s late. After a power cut, the reset button, or Stop and a new Send, they can stay at
the old value without a warning. Pair them again then.

**When two sensors are due at once,** the second one is sent a second or more late, as receivers need a pause between them. A
display can miss that transmission. It keeps its rhythm and shows the next one.

## REST API

| Request                         | Token | Purpose                                                              |
|---------------------------------|-------|----------------------------------------------------------------------|
| `GET /api/v1/status`            |       | Firmware, radio, Wi-Fi, MQTT, ESPHome and memory                     |
| `GET /api/v1/sensors`           |       | The latest reading of each accepted sensor                           |
| `GET /api/v1/sensors/auriol-8B` |       | One of them                                                          |
| `DELETE /api/v1/sensors/auriol-8B` | yes | Forgets one without a name until it is heard again                 |
| `GET /api/v1/heard?since=<n>`   |       | The latest packets heard, accepted or not                            |
| `GET /api/v1/log`               | yes   | The log as it is written, after the last 6 KB of it. For three readers |
| `POST /api/v1/receiver`         | yes   | `{"mode": "raw"}`: switches the [mode](#radio-modes) of the receiver |
| `GET /api/v1/transmit`          |       | What is [sent](#transmitting), how old it is, and what has no value  |
| `POST /api/v1/transmit`         | yes   | `{"id": "rubicson-5A", "temperature": 21.5}`: a value to send       |
| `DELETE /api/v1/transmit/rubicson-5A` | yes | Stops sending it                                                 |
| `GET /api/v1/settings`          | yes   | Settings without secrets                                             |
| `GET /api/v1/settings/secrets`  | yes   | The Wi-Fi and MQTT passwords                                         |
| `PATCH /api/v1/settings`        | yes   | Changes what is named; the reply says whether the device restarts    |
| `POST /api/v1/firmware`         | yes   | An image as the raw body                                             |
| `POST /api/v1/firmware/url`     | yes   | `{"url": "https://...", "verify": true}`: downloads the image        |
| `POST /api/v1/restart`          | yes   |                                                                      |
| `POST /api/v1/factory-reset`    | yes   | Erases the settings                                                  |

Send the token as `Authorization: Bearer <token>`, and `Content-Type: application/json` with changes other than firmware.
Errors are `{"error": "..."}`.

```sh
curl -X PATCH -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
    -d '{"accept_any": false, "sensors": [{"id": "auriol-8B", "name": "Freezer"}]}' http://esp32temp-47b504.local/api/v1/settings
```

The MQTT password is erased when the broker's host changes, and the Wi-Fi password when the network does, unless the same request
has a new one.

A wireless sensor not heard for 10 minutes is offline, and a wired one after two missed readings.

**To clean up sensors without a name,** press **Forget** under those that are offline on the Overview. The button is there once the
admin token is given. The sensor's MQTT topics and entities in Home Assistant are removed too. It comes back if it is heard again.
Named ones are removed under Names in Settings.

## MQTT

All messages are retained. With the topic `esp32temp`:

| Topic                              | Payload                                                                   |
|------------------------------------|---------------------------------------------------------------------------|
| `esp32temp/status`                 | `online` or `offline`: the device                                         |
| `esp32temp/uptime`                 | JSON: `uptime` in seconds, once a minute                                  |
| `esp32temp/freezer`                | JSON: `temperature`, `humidity`, `battery_low`, `channel`, `rssi_dbm`, `last_heard` |
| `esp32temp/281CB801000000A2`       | JSON: `temperature`, `last_heard`: a wired sensor without a name          |
| `esp32temp/<sensor>/availability`  | `online` or `offline`: the sensor                                         |

**The topic of a sensor is its name** in lower case, with `_` for spaces and other characters: Jääkaappi is `jaakaappi`, and
Kids' room is `kids_room`. A renamed sensor therefore gets a new topic and new entities in Home Assistant, and the old ones are
removed. A sensor without a name has its ID as the topic, such as `esp32temp/auriol-8B`. For wired ones these are the topics
of version 2.

After a restart, the device asks the broker which sensors without a name it had there. They are offline until they are heard, or
forgotten, instead of staying online with an old value.

Two boards that use the same broker need different topics, such as `esp32temp` and `esp32temp-dev`.

`mqtts://` uses TLS 1.2 or 1.3. The broker's certificate is checked against the public certificate authorities, or against
the PEM certificate in the settings: a private CA's, or the broker's own if it is self-signed. The certificate must name
the address in the settings. "Check the broker's TLS certificate" (`mqtt.verify`) turns the check off. The connection is
then still encrypted, but anyone able to intercept it can pose as the broker and read the password.

## ESPHome

Add the ESPHome integration in Home Assistant with the device's address and port 6053. It is not encrypted. mDNS
finds the device only from its own subnet. With MQTT discovery on as well, Home Assistant shows each sensor twice. The
IDs of the entities follow the names like the MQTT topics do. Those of wired sensors without a name are the same as in version 2.

## Build, flash, test

The `esp` Rust toolchain, `ldproxy` and `espflash` are needed. The first build downloads ESP-IDF v6.1.1.

```sh
export ESPFLASH_PORT=/dev/serial/by-id/...
./flash c3              # build, then write bootloader, partition table and firmware
./flash c3 --erase      # the same, but erase the whole chip first
./test                  # tests on the host, no hardware needed
./make_ota_image c3     # build an image for an update over the network
```

`wroom32` instead of `c3` builds for the ESP-WROOM-32.

**A board that ran version 1 or 2 must be flashed over USB with `--erase` once**: the partition table and the settings are
different.

**From 3.0 to 3.1** the settings are kept, but sensors with a name get new MQTT topics and new entities in Home Assistant,
over MQTT and ESPHome alike, as these now follow the name instead of the ID. The old topics are removed from the broker.
Change your automations and dashboards to the new ones.

Upload an image on the Maintenance page, or enter a URL to download it from. A damaged image, one for other firmware or an
older version is refused. A new image that restarts before it has joined the network is rolled back.

The URL can be `http://` or `https://`. The server's certificate must be from a public certificate authority, unless the
check is turned off on the page, or with `"verify": false` in the request. Turn it off for a self-signed certificate. The
connection is then encrypted, but anyone able to intercept it can install firmware of their own.

An image takes 1.98 of the 2.03 MB of a slot. RAM is the tighter limit: some 72 KB is free with MQTT over TLS. A download
over HTTPS needs most of that, so MQTT pauses during an update. Everything but the log then gets only the answer that an
update is running.

Dependencies follow the latest releases, except `libc`, held at 0.2.191: 0.2.192 does not build with esp-idf-sys 0.39.0.
After changing the ESP-IDF components in `Cargo.toml`, also delete `components_esp32*.lock` and touch
`sdkconfig.defaults`, or the old versions stay in use.

## Log

```sh
TOKEN=... ./monitor esp32temp-47b504.local | tee -a esp32temp.log     # over the network
TOKEN=... ./monitor esp32temp-47b504.local raw                        # the same, in another radio mode
```

The same lines go to the USB serial port. Their time is in UTC, or `up` and the seconds since the start until the clock is
set.

**Do not keep the USB serial port open while receiving**, at least not without trying it. Next to one router, an open port
raised the noise over the whole band from below the sensor's -66 dBm to -53 dBm, and nothing was decoded. It chopped the
signal in steps of 1 ms, the frame time of USB. Every transmission arrived again as soon as the port was closed, with the
cable still plugged in for power. At a desktop computer an open port did no harm.

## Radio modes

`./monitor <address> <mode>` switches over the network. Over the USB serial port, send a single key. The firmware starts in
decode mode. It accepts no sensors in scan and FSK raw mode.

| Key | Mode                                                                          |
|-----|-------------------------------------------------------------------------------|
| `d` | Decode: one summary and one verdict per burst                                 |
| `r` | Raw: pulse/gap lengths in us of each burst, one line per packet, then decode  |
| `u` | Unfiltered: every span including noise, and decoding goes on                  |
| `f` | FSK raw: the same for the [Emax protocol](#emax-protocol), while there is a strong signal  |
| `s` | Scan: peak RSSI in 36 steps over 433.05-434.79 MHz, reported every 10 s       |
| `?` | Show the mode and the keys                                                    |

Every 30 s a status line shows the edge rate, lost edges and peak RSSI. With no transmission, a peak near -78 dBm and
some 750 edges/s of noise are normal at a desk. Keep the antenna away from other electronics: moving the receiver lowered
that peak to -84 dBm or less, and weak packets (-73 dBm) then arrived nearly undamaged.

## Auriol 4-LD5210 protocol

Found by observing one sensor and comparing with its display.

The carrier moves with the sensor's temperature: about 434.05 MHz at 24 C, and about 433.92 MHz in a freezer. The receiver
is tuned between them, at 433.95 MHz with a 325 kHz filter. That covers both, but has only been tried with the sensor in
the freezer so far. The frequency is `CENTER_HZ` in `src/device/radio.rs`; use scan mode to find it for other hardware.

Bits are sent as a pulse of about 500 us followed by a gap: 1000 us is 0, 2000 us is 1, and 4000 us ends the packet.
Each transmission repeats the packet at least 12 times. Usually 11 copies arrive, because the first one is often damaged.

| Bits | Field             | Observed                                                              |
|------|-------------------|-----------------------------------------------------------------------|
| 8    | ID                | 0x8B, unchanged after an hour and a half without batteries            |
| 1    | Battery OK        | Always 1. A low battery has not been seen                             |
| 1    | Transmit button?  | Always 0. No button found on the sensor                               |
| 2    | Channel - 1       | Matches all three switch positions                                    |
| 12   | Temperature x 10  | Matches the display. Two's complement: seen down to -17.0 in a freezer |
| 4    | Constant          | 1111                                                                  |
| 8    | Humidity in %     | Matches the display                                                   |
| 1    | Unknown           | Always 0. Not a parity bit: it stays 0 when a single other bit changes |

The interval depends on the channel: 57 s on 1, 67 s on 2 and 79 s on 3.

A reading is accepted if at least 3 packets of a burst are identical, the constant is 1111 and the humidity is at most
100 %.

## Bresser protocol

Sent by the Clas Ohlson 36-6720 and 36-6726, and originally by the Bresser 3CH. The pulses are nearly those of the
[GT-WT-03](#gt-wt-03-protocol), and the packets have the same length. The check byte tells which one it is.

| Bits | Field              | Observed with a Clas Ohlson 36-6720                      |
|------|--------------------|----------------------------------------------------------|
| 8    | ID                 | 0xB5 and 0x47 from two sensors. Stays the same without batteries |
| 1    | Battery low        | 0, also with 2.57 V. Known to be 1 when low              |
| 1    | Test button        | 0                                                        |
| 2    | Channel            | 1                                                        |
| 12   | Temperature        | Tenths of a degree Fahrenheit, plus 900. Matches the display after conversion to Celsius |
| 8    | Humidity in %      | Wrong: 10 to 14 in a room with 30 %, and lower when breathed on. Right from a 36-6726, see below |
| 8    | Check byte         | Sum of the four bytes before it                          |
| 1    | None               | 0                                                        |

The Clas Ohlson 36-6726 sends the same, with a channel of 1 to 3 from its switch and a humidity that is right: 30 % in the same
room, and up to 93 % when breathed on. Only the channel can tell the two models apart: a 36-6720 has no switch and is always on
channel 1. So the humidity is always passed on from channels 2 and 3, but from channel 1 only for sensors that have
`"humidity": true` in the settings. Otherwise the API has it as `humidity_unverified` under `heard`, and nowhere else.

Both send each reading twice: first some 10 packets of the [Nexus protocol](#nexus-protocol), and 0.9 s later some 24 of this
one, with the same ID, temperature and humidity byte in all of 262 cases from a 36-6720. The first ones usually have 16 zeros
after their 36 bits. Only the others are used, as they have a check byte, and Listen leaves out the first ones when the others
arrive within 3 s. Before that, a new sensor can show up as a Nexus for a second.

What is "known" is from the description in [rtl_433](https://github.com/merbanan/rtl_433/blob/master/src/devices/bresser_3ch.c).

## Emax protocol

Sent by the Horisont 193006, and by sensors for weather stations of many names, the Altronics X7064A among them. It is the
only one here that uses FSK: the carrier stays on and its frequency carries the bits, 90 us each, the higher one for 1.

One CC1101 receives this and the others. In decode mode, a carrier that stays on for some 6 ms is no pulse of the other
sensors. The radio then switches to FSK until the carrier ends, and hears nothing else for about 0.1 s. The packet comes three
times in 110 ms, so the first copy is lost and the other two arrive. A signal weaker than `CARRIER_DBM` in
`src/device/snooper.rs`, -80 dBm, does not make it switch. The other modes do not switch either; FSK raw mode shows only these.

Each copy has alternating bits, the bytes CA CA 54, and these 32 bytes:

| Bits | Field             | Observed with a Horisont 193006                          |
|------|-------------------|----------------------------------------------------------|
| 12   | Constant          | 0xAAA                                                    |
| 4    | Channel           | Matches all three switch positions                       |
| 12   | ID                | 0x47B and 0xA05, and another one with other batteries    |
| 1    | Battery low       | 0 with new batteries, 1 with 2.57 V                      |
| 1    | Transmit button   | 1 when TX was pressed                                    |
| 2    | Type              | 01                                                       |
| 4    | Constant          | 0xA                                                      |
| 8    | Temperature       | Highest 8 of 12 bits: in tenths of a degree Celsius, plus 500 |
| 8    | Constant          | 0xAA                                                     |
| 4    | Temperature       | Lowest 4 bits. Matches the display                       |
| 8    | Humidity in %     | Matches the display                                      |
| 184  | Constant          | 0xAA 23 times. Up to 10 wrong bits are accepted          |
| 8    | Check byte        | Sum of the 31 bytes before it, less 0x9A                 |

The constant bits make one copy enough. The protocol is described in
[rtl_433](https://github.com/merbanan/rtl_433/blob/master/src/devices/emax.c), which knows the check byte and the temperature in
Celsius with type 11 only. Sensors that send Fahrenheit do not subtract 0x9A, and are rejected here.

## GT-WT-03 protocol

Sent by the Biltema 84-0807, and originally by the Globaltronics GT-WT-03. Here the pulses carry the bits: a pulse of 250 us
and a gap of 600 us is 0, 530 us and 320 us is 1. Four pulses and gaps of 850 us start each packet. The next packet follows at
once, and some 21 copies arrive.

The noise filter for the other sensors removes such short pulses, so everything received goes through a second, faster filter
with a decoder of its own. Raw mode shows only what the slower filter lets through; use unfiltered mode for these sensors.

| Bits | Field             | Observed with a Biltema 84-0807                          |
|------|-------------------|----------------------------------------------------------|
| 8    | ID                | 0x59 and 0x1F from two sensors. Stays the same without batteries and on another channel |
| 8    | Humidity in %     | Matches the display. Known to be 10 when it shows LL and 110 when it shows HH, which is reported as 100 % |
| 1    | Battery low       | 0 with new batteries, 1 with 2.30 V                      |
| 1    | Transmit button   | 1 when TX was pressed                                    |
| 2    | Channel - 1       | Matches all three switch positions                       |
| 12   | Temperature x 10  | Matches the display. Two's complement, in Celsius even when the display shows Fahrenheit |
| 8    | Check byte        | See below                                                |
| 1    | None              | 0                                                        |

The check byte starts as 0x2D. Each bit that is 1 in the first four bytes changes it (XOR) by the value for its place in the
byte, from the highest: 0x00, 0x80, 0x40, 0x20, 0x10, 0x88, 0xC4, 0x62. The highest bit of a byte is thus not checked: one bit
of the ID, one of the humidity, the battery bit, and the bit worth 12.8 degrees of the temperature. That is why this protocol
needs 3 identical copies too.

Once in 256 times, the check byte of a [Bresser](#bresser-protocol) is this one as well by chance. If the temperature or humidity
would then be impossible, or if only the Bresser has been heard with that ID in the last 10 minutes, it is a Bresser.

What is "known" is from the description in [rtl_433](https://github.com/merbanan/rtl_433/blob/master/src/devices/gt_wt_03.c),
and so is the check byte.

## Nexus protocol

Sent by the Clas Ohlson 36-9236. Everything is as in the [Rubicson protocol](#rubicson-protocol), 36 bits too, except that the
last 8 are the humidity. Some 10 copies arrive. The sensor's ID is written with its channel, as `nexus-1-2C`.

A packet is taken for a Rubicson if its last 8 bits are the right check byte for that, and otherwise for a Nexus if they are at
most 100. Both can be wrong: the humidity of a Nexus is that check byte once in 256 times by chance, and a damaged Rubicson can
look like a Nexus. So if only one of the two has been heard with this ID in the last 10 minutes, it is that one. In addition,
3 identical copies are needed.

A packet with the ID and channel of a [Bresser](#bresser-protocol) heard in the last 10 minutes is left out, as those send both.

A humidity of 0 is taken for a sensor that does not measure it. That, and the whole protocol, is described in
[rtl_433](https://github.com/merbanan/rtl_433/blob/master/src/devices/nexus.c).

## Prologue protocol

Sent by the Biltema 84-0820 and 84-0871. The gaps are about twice as long as those of the Auriol: 1.9 ms is 0, 3.85 ms is 1, and
8.65 ms ends the packet. The receiver tries both kinds on everything it hears. Each transmission has 7 copies of a packet. There
is no check byte, so a packet is accepted if at least 3 copies are identical, the type is right and the humidity is possible.

| Bits | Field             | Observed with a Biltema 84-0820                          |
|------|-------------------|----------------------------------------------------------|
| 4    | Type              | 9. Other sensors are known to send 5                     |
| 8    | ID                | Often another one after a start: 11 different ones in some 15 starts |
| 1    | Battery low       | 0 with 3.15 V and 3.19 V, 1 with 2.30 V. Always 0 in the first packet after a start |
| 1    | Transmit button   | 1 when TX was pressed                                    |
| 2    | Channel - 1       | Matches all three switch positions                       |
| 12   | Temperature x 10  | Two's complement                                         |
| 8    | Humidity in %     | 34 to 99. 0xCC below about -20 C, which is reported as none. Known to be the same from sensors that do not measure it |
| 1    | Unknown           | 1. Not sent by all sensors                               |

What is "known" is from the description in [rtl_433](https://github.com/merbanan/rtl_433/blob/master/src/devices/prologue.c).
It has the battery bit the other way round: 1 for a good battery.

## Rubicson protocol

Sent by the sensors of the Bright 021295, the Horisont 193002 and the MTX 86-01355, which are the same, and by the Suomen
Lämpömittari 7351. Pulses, gaps and the first 28 bits are those of the Auriol, but the packet has 36 bits instead of
37, and its last 8 are a check byte instead of the humidity: a CRC-8 with polynomial 0x31 and start value 0x6C, over the 28
bits before it and four zero bits. The sensor's ID is written as `rubicson-FB`. It can be another one after every start.

The first three send only 6 copies, the 7351 sends 12. All have one more gap before the one that ends each of them. That
of the 7351 is too short for a bit, about 0.45 ms. That of the others is 1.5 ms, or 1.8 ms with weak batteries, and looks like
a 37th bit that is 1. It is dropped if the check byte before it is right. The last bit of an Auriol is 0. The battery bit is 1
with new batteries. With 2.30 V, that of the first three is 0 from the first transmission on.

Apart from that, the number of bits tells the two protocols apart, and a wrong check byte rejects the packet. Packets of other
lengths are printed as rejected.

## Code

`src/*.rs` is plain Rust with the host tests; `src/device/` needs the chip.

| File                          | Purpose                                                    |
|-------------------------------|------------------------------------------------------------|
| `src/decoder.rs`              | Pulses to readings                                         |
| `src/fsk.rs`                  | The same for FSK                                           |
| `src/transmit.rs`             | Readings to pulses, and when to send them                  |
| `src/relay.rs`                | Values to send from MQTT messages                          |
| `src/ds18b20.rs`              | DS18B20 data format                                        |
| `src/sensor.rs`               | Sensor IDs and what all sensors have in common             |
| `src/registry.rs`             | What was heard, and the latest reading of each sensor      |
| `src/settings.rs`             | Settings, their validation and the admin token             |
| `src/logging.rs`              | Time of the log lines, and the latest ones for the network |
| `src/publish.rs`              | MQTT topics and Home Assistant discovery                   |
| `src/esphome.rs`              | ESPHome native API protocol                                |
| `src/device/app.rs`           | State shared by the tasks, and settings in flash           |
| `src/device/board.rs`         | Pins of the supported boards                               |
| `src/device/wired.rs`         | Reads the DS18B20; `onewire.rs` wraps ESP-IDF's driver     |
| `src/device/edges.rs`         | Timestamps GDO0 edges in an ESP-IDF interrupt handler      |
| `src/device/radio.rs`         | CC1101 registers, tuning, RSSI and sending                 |
| `src/device/snooper.rs`       | Receive loop and its modes                                 |
| `src/device/transmitter.rs`   | Send loop                                                  |
| `src/device/console.rs`       | Keys and settings over USB serial                          |
| `src/device/logging.rs`       | Log lines with date and time, on USB and kept for the network |
| `src/device/crash.rs`         | Keeps the reason for a crash and the transmitter's schedule over a restart |
| `src/device/wifi.rs`          | Station, setup network, clock and mDNS                     |
| `src/device/http.rs`          | Web pages and REST API                                     |
| `src/device/mqtt.rs`          | MQTT sessions; `mqtt_client.rs` wraps ESP-IDF's client     |
| `src/device/esphome.rs`       | ESPHome connections                                        |
| `src/device/update.rs`        | Firmware updates over the network                          |
| `src/device/panel.rs`         | LED and BOOT button                                        |
| `case/`                       | The 3D-printed case                                        |
| `web/`                        | The web page, compressed into the firmware                 |
| `components/tls_memory/`      | Keeps mbedTLS from copying what it encrypts and decrypts   |
