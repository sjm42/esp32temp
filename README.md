# esp32auriol

A receive-only 433 MHz OOK snooper for the Auriol 4-LD5210 temperature and humidity sensor, running on an ESP32-C3 with a
CC1101 radio. It prints what it hears over USB serial.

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

GDO2 is not connected.

## Build, flash, test

The `esp` Rust toolchain, `ldproxy` and `espflash` are needed. The first build downloads ESP-IDF v6.1.1.

```sh
export ESPFLASH_PORT=/dev/serial/by-id/...
./flash            # build, then write bootloader, partition table and firmware
./flash --erase    # the same, but erase the whole chip first
./test             # decoder tests on the host, no hardware needed
```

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

The carrier was at about 434.05 MHz, 130 kHz above the nominal 433.92 MHz. Whether the sensor or the CC1101 crystal is
off is not known. With the 203 kHz filter the receiver has to be tuned to it: at 433.92 MHz nothing was decoded. The
frequency is `CENTER_HZ` in `src/radio.rs`; use scan mode to find it for other hardware.

Bits are sent as a pulse of about 500 us followed by a gap: 1000 us is 0, 2000 us is 1, and 4000 us ends the packet.
Each transmission repeats the packet at least 12 times. Usually 11 copies arrive, because the first one is often damaged.

| Bits | Field             | Observed                                                              |
|------|-------------------|-----------------------------------------------------------------------|
| 8    | ID                | 0x8B, unchanged after almost two minutes without batteries            |
| 1    | Battery OK        | Always 1. A low battery has not been seen                             |
| 1    | Transmit button?  | Always 0. No button found on the sensor                               |
| 2    | Channel - 1       | Matches all three switch positions                                    |
| 12   | Temperature x 10  | Matches the display. Two's complement: fell from 0.1 to -1.1 in a freezer |
| 4    | Constant          | 1111                                                                  |
| 8    | Humidity in %     | Matches the display                                                   |
| 1    | Unknown           | Always 0. Not a parity bit: it stays 0 when a single other bit changes |

The interval depends on the channel: 57 s on 1, 67 s on 2 and 79 s on 3.

A reading is accepted if at least 3 packets of a burst are identical, the constant is 1111 and the humidity is at most
100 %. Packets of 36 and 37 bits are parsed; other lengths are printed as rejected.

## Code

| File             | Purpose                                                      |
|------------------|--------------------------------------------------------------|
| `src/decoder.rs` | Pulses to readings. Pure Rust, with the host tests           |
| `src/edges.rs`   | Timestamps GDO0 edges in an ESP-IDF interrupt handler        |
| `src/radio.rs`   | CC1101 registers, tuning and RSSI                            |
| `src/snooper.rs` | Modes, serial keys and output                                |
