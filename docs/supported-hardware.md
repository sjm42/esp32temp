# Supported hardware

## Contents

- [All of them in a table](#all-supported-sensors)
- [Using several sensors](#using-several-sensors)
- [Prices and shops](#prices-and-shops)
- [In a freezer](#in-a-freezer)
- Sensors with pictures and what their labels say:
  - [Biltema 84-0807](#biltema-84-0807)
  - [Biltema 84-0820](#biltema-84-0820)
  - [Biltema 84-0871](#biltema-84-0871)
  - [Bright 021295 (Jula)](#bright-021295-jula)
  - [Clas Ohlson 36-6720](#clas-ohlson-36-6720)
  - [Clas Ohlson 36-6726](#clas-ohlson-36-6726)
  - [Clas Ohlson 36-9236](#clas-ohlson-36-9236)
  - [Horisont 193002 (Rusta)](#horisont-193002-rusta)
  - [Horisont 193006 (Rusta)](#horisont-193006-rusta)
  - [MTX Basic 86-01355 (Motonet)](#mtx-basic-86-01355-motonet)
  - [Suomen Lämpömittari 7350](#suomen-lämpömittari-7350)

## All supported sensors

| Device                                                      | Type                              | Protocol                                        | Channel switch | ID after a battery change |
|-------------------------------------------------------------|-----------------------------------|-------------------------------------------------|----------------|---------------------------|
| DS18B20                                                     | Wired, temperature                | 1-Wire                                          | N/A            | Stays the same            |
| Auriol 4-LD5210                                             | 433 MHz, temperature and humidity | [Auriol](../README.md#auriol-4-ld5210-protocol) | 1-2-3          | Stays the same            |
| [Biltema 84-0807](#biltema-84-0807)                         | 433 MHz, temperature and humidity | [GT-WT-03](../README.md#gt-wt-03-protocol)      | 1-2-3          | Stays the same            |
| [Biltema 84-0820](#biltema-84-0820)                         | 433 MHz, temperature and humidity | [Prologue](../README.md#prologue-protocol)      | 1-2-3          | Often changes             |
| [Biltema 84-0871](#biltema-84-0871)                         | 433 MHz, temperature and humidity | [Prologue](../README.md#prologue-protocol)      | 1-2-3          | Often changes             |
| [Bright 021295 (Jula)](#bright-021295-jula)                 | 433 MHz, temperature              | [Rubicson](../README.md#rubicson-protocol)      | None           | **Changes**               |
| [Clas Ohlson 36-6720](#clas-ohlson-36-6720)                 | 433 MHz, temperature              | [Bresser](../README.md#bresser-protocol)        | None           | Stays the same            |
| [Clas Ohlson 36-6726](#clas-ohlson-36-6726)                 | 433 MHz, temperature and humidity | [Bresser](../README.md#bresser-protocol)        | 1-2-3          | Stays the same            |
| [Clas Ohlson 36-9236](#clas-ohlson-36-9236)                 | 433 MHz, temperature and humidity | [Nexus](../README.md#nexus-protocol)            | 1-2-3          | Changes                   |
| [Horisont 193002 (Rusta)](#horisont-193002-rusta)           | 433 MHz, temperature              | [Rubicson](../README.md#rubicson-protocol)      | None           | **Changes**               |
| [Horisont 193006 (Rusta)](#horisont-193006-rusta)           | 433 MHz, temperature and humidity | [Emax](../README.md#emax-protocol)              | 1-2-3          | Changes                   |
| [MTX Basic 86-01355 (Motonet)](#mtx-basic-86-01355-motonet) | 433 MHz, temperature              | [Rubicson](../README.md#rubicson-protocol)      | None           | **Changes**               |
| [Suomen Lämpömittari 7350](#suomen-lämpömittari-7350)       | 433 MHz, temperature              | [Rubicson](../README.md#rubicson-protocol)      | None           | **Changes**               |

Wiring of the DS18B20 and the radio, and the radio protocols, are in the [README](../README.md).

## Using several sensors

The more co-operative ones have a permanent ID, a channel switch or both. After a battery change, there is nothing to do for
them:

| Device                   | Channel switch | ID after a battery change | List it as      | How many |
|--------------------------|----------------|---------------------------|-----------------|----------|
| DS18B20                  | N/A            | Stays the same            | Not needed      | Any      |
| Auriol 4-LD5210          | 1-2-3          | Stays the same            | `auriol-8B`     | Any      |
| Biltema 84-0807          | 1-2-3          | Stays the same            | `gtwt03-1-59`   | Any      |
| Clas Ohlson 36-6720      | None           | Stays the same            | `bresser-1-47`  | Any      |
| Clas Ohlson 36-6726      | 1-2-3          | Stays the same            | `bresser-2-E0`  | Any      |
| Biltema 84-0820, 84-0871 | 1-2-3          | Often changes             | `prologue-1-XX` | 3 in all |
| Clas Ohlson 36-9236      | 1-2-3          | Changes                   | `nexus-1-XX`    | 3        |
| Horisont 193006 (Rusta)  | 1-2-3          | Changes                   | `emax-1-XX`     | 3        |

With a permanent ID, list each sensor by its own. The others are told apart by their channel: `XX` stands for whichever one is
on it, so give each its own. The channels are shared by all sensors of the same protocol, but not with those of another. A
neighbour's sensor on the same channel would be mixed up with yours.

> [!WARNING]
> **These choose another ID at every start, and have no channel switch:** Bright 021295 (Jula), Horisont 193002 (Rusta),
> MTX Basic 86-01355 (Motonet) and Suomen Lämpömittari 7350.
>
> One of them works well, listed as `rubicson-XX`. With more, the others have to be listed by their IDs, and
> [replaced on the Listen page](../README.md#replacing-a-sensor) after each battery change. They keep their names and history
> then. All four count together, as they use the same protocol.
>
> Their own displays can also lose the sensor then. Taking the batteries out of the display for a moment helped with the
> Horisont 193002.

## Prices and shops

Prices in Finnish web shops on 2026-12-27:

| Product | Contents | Shop | Price |
| --- | --- | --- | ---: |
| Biltema 84-0807 | Sensor | [Biltema](https://www.biltema.fi/toimisto---tekniikka/saaasemat/lisaanturi-tuotteeseen-84-0806-2000053726) | 9.95 € |
| Biltema 84-0820 | Sensor | [Biltema](https://www.biltema.fi/toimisto---tekniikka/lampomittarit/ulkolampomittarit/lisaanturi-tuotteeseen-84-0866-2000050832) | 11.95 € |
| Biltema 84-0871 | Sensor | [Biltema](https://www.biltema.fi/toimisto---tekniikka/saaasemat/lisaanturi-tuotteeseen-84-0865-2000050833) | 9.95 € |
| Bright 021295 | Sensor and display | [Jula](https://www.jula.fi/catalog/koti/kuluttajaelektroniikka/lampomittarit-ja-saaasemat/digitaaliset-lampomittarit/sisa-ulkolampomittari-021295/) | 9.99 € |
| Clas Ohlson 36-6720 | Sensor and display | Clas Ohlson: [36-6720](https://www.clasohlson.com/fi/Langaton-ulko--sisalampomittari/p/36-6720), [36-6720-1](https://www.clasohlson.com/fi/Langaton-ulko--sisalampomittari/p/36-6720-1) (black) | 14.99 € |
| Clas Ohlson 36-6726 | Sensor | [Clas Ohlson](https://www.clasohlson.com/fi/Lampotila-anturi---kosteusmittari/p/36-6726) | 9.99 € |
| Clas Ohlson 36-9236 | Sensor | [Clas Ohlson](https://www.clasohlson.com/fi/Lampotila-anturi---kosteusanturi-saaasemaan/p/36-9236) | 9.99 € |
| Horisont 193002 | Sensor and display | [Rusta](https://www.rusta.com/fi-fi/keittio-ja-koti/sahko-ja-ilma/lampomittarit-ja-saaasemat/lampomittari-183501250101) | 9.99 €, normally 12.99 € |
| Horisont 193006 | Sensor | [Rusta](https://www.rusta.com/fi-fi/keittio-ja-koti/sahko-ja-ilma/lampomittarit-ja-saaasemat/lisaanturi-183501270101) | 7.99 €, normally 9.99 € |
| MTX Basic 86-01355 | Sensor and display | [Motonet](https://www.motonet.fi/tuote/mtx-basic-langaton-lampomittari-sisa-ja-ulkokayttoon?product=86-01355) | 9.99 € |
| Suomen Lämpömittari 7350 | Sensor and display | [Verkkokauppa.com](https://www.verkkokauppa.com/fi/product/304688/Suomen-Lampomittari-7350-langaton-sisa-ulkolampomittari-valk) | 19.99 € |

**The [Clas Ohlson 36-6726](#clas-ohlson-36-6726) is the one to buy:** it measures humidity, its ID is permanent, so that any
number of them can be used, and its channel switch helps if two should have the same ID.

## In a freezer

One of each type spent a night in a freezer, all at once, with good batteries. All were received through the closed door, their
temperatures followed each other, and none reported a low battery.

| Device                  | Lowest   | Against the Auriol | Humidity                |
|-------------------------|----------|--------------------|-------------------------|
| Auriol 4-LD5210         | -19.3 °C |                    | 33 %                    |
| Biltema 84-0807         | -21.4 °C | 2.0 °C lower       | 40 %                    |
| Biltema 84-0820         | -22.9 °C | 3.4 °C lower       | None below about -20 °C |
| Clas Ohlson 36-6720     | -20.7 °C | 0.6 °C lower       | Not measured            |
| Clas Ohlson 36-9236     | -21.6 °C | 2.7 °C lower       | 42 %                    |
| Horisont 193002 (Rusta) | -21.7 °C | 2.4 °C lower       | Not measured            |
| Horisont 193006 (Rusta) | -21.2 °C | 1.7 °C lower       | 19 %                    |

The differences are averages, and were steady. They do not tell which one is right: the sensors were not all in the same spot,
and none of them was compared with an accurate thermometer.

## Biltema 84-0807

Sold as **"Vara-anturi sääasemiin / Extra sensor för väderstation"** (extra sensor for weather stations), like the 84-0820
and the 84-0871, but it is another device: it has a display. It is an additional sensor for the weather station **Biltema
84-0806** ("Lisäanturi sääasemalle 84-0806").

It uses the [GT-WT-03 protocol](../README.md#gt-wt-03-protocol), so its ID is written like `gtwt03-1-59`.
List it as `gtwt03-1-XX` to accept whichever one is on channel 1.

| Observed with two sensors |                                                                      |
|---------------------------|----------------------------------------------------------------------|
| Sends                     | Temperature in steps of 0.1 °C, humidity, battery state, channel, TX button |
| Interval                  | 57 s on channel 1, 67 s on channel 2, 79 s on channel 3. TX sends at once |
| Channel                   | Changes without a restart. The ID stays the same                     |
| ID                        | `59` and `1F` when new, both of batch 24/19. **Both kept their ID when the batteries were replaced**, one of them even after pressing the buttons without batteries |
| C/F button                | Changes only the display. It always sends Celsius                    |
| Low battery               | Reported with two cells of 1.15 V, from the first transmission on |

| From the package and labels |                                                   |
|-----------------------------|---------------------------------------------------|
| Measures                    | Temperature: -20..+60 °C. Humidity is not mentioned, but the picture shows it |
| Frequency                   | 433 MHz, less than -5 dBm                         |
| Range                       | At most 50 m in the open                          |
| Batteries                   | 2 x AAA, not included                             |
| Controls                    | Channel switch 1-2-3, TX and C/F buttons, behind the battery cover with two screws |
| Batch                       | 24/19                                             |

| <a href="hardware/biltema-84-0807-package.jpg"><img src="hardware/biltema-84-0807-package.jpg" height="200" alt="Package"></a> | <a href="hardware/biltema-84-0807-package-back.jpg"><img src="hardware/biltema-84-0807-package-back.jpg" height="200" alt="Back of the package"></a> | <a href="hardware/biltema-84-0807-front.jpg"><img src="hardware/biltema-84-0807-front.jpg" height="200" alt="Front"></a> | <a href="hardware/biltema-84-0807-back.jpg"><img src="hardware/biltema-84-0807-back.jpg" height="200" alt="Back"></a> | <a href="hardware/biltema-84-0807-battery-compartment.jpg"><img src="hardware/biltema-84-0807-battery-compartment.jpg" height="200" alt="Buttons and channel switch"></a> |
| :---: | :---: | :---: | :---: | :---: |
| Package | Back of the package | Front | Back | Buttons and channel switch |

## Biltema 84-0820

Sold as **"Vara-anturi sääasemiin / Extra sensor för väderstation"** (extra sensor for weather stations). It is an additional
sensor for the weather station **Biltema 84-0866** ("Lisäanturi tuotteeseen 84-0866"), and has no display of its own.

It uses the [Prologue protocol](../README.md#prologue-protocol), so its ID is written like `prologue-1-96`.
List it as `prologue-1-XX` to accept whichever one is on channel 1.

| Observed with one sensor |                                                                       |
|--------------------------|-----------------------------------------------------------------------|
| Sends                    | Temperature in steps of 0.1 °C, humidity, battery state, channel, TX button |
| Interval                 | 50 s on channel 1, 56 s on channel 3. TX sends at once                |
| Channel                  | Changes at once, without a reset. The ID stays the same               |
| ID                       | **Often changes when the batteries are replaced**, or after holding RESET for 3-5 s. Listed as `prologue-1-XX`, it stays the same sensor. A short press of RESET often keeps the ID |
| Low battery              | Reported with two cells of 1.15 V, but not in the first transmission after a start |
| Humidity                 | Recovers slowly: at 99 % for 20 minutes after breathing on it         |

| From the package and labels |                                                   |
|-----------------------------|---------------------------------------------------|
| Measures                    | Temperature: outdoors -20..+50 °C. Humidity is not mentioned |
| Frequency                   | 433 MHz, less than 10 dBm                         |
| Range                       | At most 30 m                                      |
| Batteries                   | 2 x AAA, not included                             |
| Size                        | 64 x 64 x 20 mm                                   |
| Controls                    | Channel switch 1-2-3, TX and RESET buttons, behind the battery cover |
| Batch                       | 22/08                                             |

| <a href="hardware/biltema-84-0820-package.jpg"><img src="hardware/biltema-84-0820-package.jpg" height="200" alt="Package"></a> | <a href="hardware/biltema-84-0820-package-back.jpg"><img src="hardware/biltema-84-0820-package-back.jpg" height="200" alt="Back of the package"></a> | <a href="hardware/biltema-84-0820-front.jpg"><img src="hardware/biltema-84-0820-front.jpg" height="200" alt="Front"></a> | <a href="hardware/biltema-84-0820-back.jpg"><img src="hardware/biltema-84-0820-back.jpg" height="200" alt="Back"></a> | <a href="hardware/biltema-84-0820-battery-compartment.jpg"><img src="hardware/biltema-84-0820-battery-compartment.jpg" height="200" alt="Buttons and channel switch"></a> |
| :---: | :---: | :---: | :---: | :---: |
| Package | Back of the package | Front | Back | Buttons and channel switch |

## Biltema 84-0871

Sold as **"Vara-anturi sääasemiin / Extra sensor för väderstation"** (extra sensor for weather stations). It is an additional
sensor for the weather station **Biltema 84-0865**, and has no display of its own.

It looks like the [84-0820](#biltema-84-0820) with a Biltema logo on the front, has the same data on its package, and uses the
same [Prologue protocol](../README.md#prologue-protocol): list it as `prologue-1-XX`. The sensor in the pictures is of batch
24/46, the other one that was tested of 24/31. **Nothing it sends tells the two models apart**; give each sensor its own channel and a name.

| Observed with two sensors |                                                                      |
|--------------------------|-----------------------------------------------------------------------|
| Interval                 | 50 s on channel 1, 53 s on channel 2, 56 s on channel 3. TX sends at once |
| ID                       | `9D` and `9E` when new. The first one had `95` after two minutes without batteries |
| Low battery              | Reported by the first one with two cells of 1.15 V, but not in the first transmission after a start |

| <a href="hardware/biltema-84-0871-package.jpg"><img src="hardware/biltema-84-0871-package.jpg" height="200" alt="Package"></a> | <a href="hardware/biltema-84-0871-package-back.jpg"><img src="hardware/biltema-84-0871-package-back.jpg" height="200" alt="Back of the package"></a> | <a href="hardware/biltema-84-0871-front.jpg"><img src="hardware/biltema-84-0871-front.jpg" height="200" alt="Front"></a> | <a href="hardware/biltema-84-0871-back.jpg"><img src="hardware/biltema-84-0871-back.jpg" height="200" alt="Back"></a> | <a href="hardware/biltema-84-0871-battery-compartment.jpg"><img src="hardware/biltema-84-0871-battery-compartment.jpg" height="200" alt="Buttons and channel switch"></a> |
| :---: | :---: | :---: | :---: | :---: |
| Package | Back of the package | Front | Back | Buttons and channel switch |

## Bright 021295 (Jula)

Sold by Jula as **"Lämpömittari / Termometer / Thermometer"** under its brand Bright, item number 021295, model EM3351K. The
label calls it "Wireless thermometer white". A set of a display and an outdoor sensor without a display.

It looks the same as the [MTX Basic 86-01355](#mtx-basic-86-01355-motonet), and its sensor sends the same: the
[Rubicson protocol](../README.md#rubicson-protocol) with one more gap before the end of each packet. What is said about the ID,
the pairing and `rubicson-XX` there is true here too.

| Observed with two sensors |                                                         |
|---------------------------|---------------------------------------------------------|
| Sends                     | Temperature in steps of 0.1 °C, battery state           |
| Interval                  | 57 s                                                    |
| Channel                   | Always 1. The sensor has no switch and no button        |
| ID                        | Another one at every start: `D6`, then `2E`. The second sensor had `5A`, then `58` |
| Low battery               | Reported with two cells of 1.15 V, from the first transmission on. The display shows a battery symbol then |

| From the package and labels |                                          |
|-----------------------------|------------------------------------------|
| Measures                    | Temperature: -39.9..+59.9 °C             |
| Range                       | At most 60 m                             |
| Batteries                   | 2 x AAA for each part, not included      |
| Batch                       | 2356676-2026                             |
| EAN                         | 7330571530693                            |

| <a href="hardware/bright-021295-package.jpg"><img src="hardware/bright-021295-package.jpg" height="200" alt="Package"></a> | <a href="hardware/bright-021295-package-back.jpg"><img src="hardware/bright-021295-package-back.jpg" height="200" alt="Back of the package"></a> | <a href="hardware/bright-021295-package-side.jpg"><img src="hardware/bright-021295-package-side.jpg" height="200" alt="Side of the package"></a> | <a href="hardware/bright-021295-front.jpg"><img src="hardware/bright-021295-front.jpg" height="200" alt="Display and sensor"></a> | <a href="hardware/bright-021295-back.jpg"><img src="hardware/bright-021295-back.jpg" height="200" alt="Back: sensor above, display below"></a> |
| :---: | :---: | :---: | :---: | :---: |
| Package | Back of the package | Side of the package | Display and sensor | Back: sensor above, display below |

## Clas Ohlson 36-6720

Sold as **"Indoor/Outdoor Wireless Thermometer"**, "Langaton ulko-/sisälämpömittari" in Finnish: a display and one sensor. The
labels also call it 36-6720 V.2 and E0139ST2.

It uses the [Bresser protocol](../README.md#bresser-protocol), so its ID is written like `bresser-1-47`. It sends every reading
in the Nexus protocol as well, which the firmware leaves out.

| Observed with two sensors |                                                                      |
|---------------------------|----------------------------------------------------------------------|
| Sends                     | Temperature in steps of 0.1 °F, battery state. No usable humidity    |
| Interval                  | 114 s                                                                |
| Channel                   | Always 1. The sensor has no switch and no button                     |
| ID                        | `B5` and `47`. **Stays the same when the batteries are replaced**, one of them even after nine hours without |
| Low battery               | Not reported with two cells of 1.285 V. The display has a symbol for it, which stayed off. Lower voltages were not tried |
| Signal                    | One was hardly received, at -79 dBm, until it was put upright in about the same place. Then it had -58 dBm |

| From the package and labels |                                                   |
|-----------------------------|---------------------------------------------------|
| Measures                    | Temperature                                       |
| Frequency                   | 433.92 MHz                                        |
| Batteries                   | Sensor 2 x AA, display 2 x AAA, not included      |
| Batch                       | 26071336754                                       |
| EAN                         | 7393173293335                                     |

| <a href="hardware/clas-ohlson-36-6720-package.jpg"><img src="hardware/clas-ohlson-36-6720-package.jpg" height="200" alt="Package"></a> | <a href="hardware/clas-ohlson-36-6720-package-back.jpg"><img src="hardware/clas-ohlson-36-6720-package-back.jpg" height="200" alt="Back of the package"></a> | <a href="hardware/clas-ohlson-36-6720-front.jpg"><img src="hardware/clas-ohlson-36-6720-front.jpg" height="200" alt="Display and sensor"></a> | <a href="hardware/clas-ohlson-36-6720-back.jpg"><img src="hardware/clas-ohlson-36-6720-back.jpg" height="200" alt="Back"></a> |
| :---: | :---: | :---: | :---: |
| Package | Back of the package | Display and sensor | Back |

## Clas Ohlson 36-6726

Sold as **"Extra Temperature Sensor/Hygrometer"**, "Lämpötila-anturi/kosteusmittari" in Finnish. It is an additional sensor for the
hygrometer **Clas Ohlson 36-6725** and the weather stations **36-6724** and **36-6832**, without a display. The label also calls it
E0666TH. It looks like the sensor of the [36-6720](#clas-ohlson-36-6720), but has a channel switch and measures humidity.

It uses the [Bresser protocol](../README.md#bresser-protocol), so its ID is written like `bresser-2-E0`. **Set it to channel 2 or 3,
and the humidity is used as it is.** On channel 1, tick Humidity next to its name in Settings. Without that the humidity is left
out there, as the 36-6720, which is always on channel 1, sends a wrong one.

| Observed with two sensors |                                                                      |
|---------------------------|----------------------------------------------------------------------|
| Sends                     | Temperature in steps of 0.1 °F, humidity, battery state, channel     |
| Interval                  | 114 s on channel 1, 134 s on channel 2, 158 s on channel 3           |
| Channel                   | All three work. A change takes effect at the next transmission, without a restart |
| ID                        | `E0` and `57`. **Stays the same when the batteries are replaced**, one of them after 7 minutes without, and on another channel |
| Humidity                  | 30 % in a room with 30 to 35 %, and up to 93 % when breathed on. Back at 41 % after half an hour |
| Low battery               | Reported below about 2 V, not with two cells of 1.27 V or at about 2.2 V. Nearly empty cells then failed while sending, before the part that the firmware uses, so that the sensor only went silent |

| From the package and labels |                                                   |
|-----------------------------|---------------------------------------------------|
| Measures                    | Temperature and humidity                          |
| Frequency                   | 433.92 MHz                                        |
| Batteries                   | 2 x AA, not included                              |
| Controls                    | Channel switch in the battery compartment         |
| Batch                       | 26081338175                                       |
| EAN                         | 7393173293298                                     |

| <a href="hardware/clas-ohlson-36-6726-package.jpg"><img src="hardware/clas-ohlson-36-6726-package.jpg" height="200" alt="Package"></a> | <a href="hardware/clas-ohlson-36-6726-package-back.jpg"><img src="hardware/clas-ohlson-36-6726-package-back.jpg" height="200" alt="Back of the package"></a> | <a href="hardware/clas-ohlson-36-6726-package-side.jpg"><img src="hardware/clas-ohlson-36-6726-package-side.jpg" height="200" alt="Side of the package"></a> | <a href="hardware/clas-ohlson-36-6726-front.jpg"><img src="hardware/clas-ohlson-36-6726-front.jpg" height="200" alt="Front"></a> | <a href="hardware/clas-ohlson-36-6726-back.jpg"><img src="hardware/clas-ohlson-36-6726-back.jpg" height="200" alt="Back"></a> | <a href="hardware/clas-ohlson-36-6726-battery-compartment.jpg"><img src="hardware/clas-ohlson-36-6726-battery-compartment.jpg" height="200" alt="Channel switch"></a> |
| :---: | :---: | :---: | :---: | :---: | :---: |
| Package | Back of the package | Side of the package | Front | Back | Channel switch |

## Clas Ohlson 36-9236

Sold as **"Extra Sensor for 36-8991"**, "Lämpötila-anturi/kosteusmittari" in Finnish. It is an additional sensor for the weather
station **Clas Ohlson 36-8991**, with a display of its own. The label also calls it S692.

It uses the [Nexus protocol](../README.md#nexus-protocol), so its ID is written like `nexus-1-2C`.
**List it as `nexus-1-XX`**, whichever one is on channel 1, as its ID changes with the batteries.

| Observed with two sensors |                                                                      |
|---------------------------|----------------------------------------------------------------------|
| Sends                     | Temperature in steps of 0.1 °C, humidity, battery state, channel     |
| Interval                  | 57 s on channel 1, 67 s on channel 2, 79 s on channel 3              |
| Channel                   | All three work                                                       |
| ID                        | **Another one after a battery change**: `2C` became `AC`, and `80` became `50` |
| Low battery               | Reported with two cells of 1.15 V, from the first transmission on. The display shows a battery symbol then, and can hardly be read |

| From the package and labels |                                                   |
|-----------------------------|---------------------------------------------------|
| Measures                    | Temperature and humidity                          |
| Batteries                   | 2 x AAA, not included                             |
| Controls                    | Channel switch 1-2-3 in the battery compartment   |
| Batch                       | 24091281582                                       |
| EAN                         | 7393173400085                                     |

| <a href="hardware/clas-ohlson-36-9236-package.jpg"><img src="hardware/clas-ohlson-36-9236-package.jpg" height="200" alt="Package"></a> | <a href="hardware/clas-ohlson-36-9236-package-back.jpg"><img src="hardware/clas-ohlson-36-9236-package-back.jpg" height="200" alt="Back of the package"></a> | <a href="hardware/clas-ohlson-36-9236-front.jpg"><img src="hardware/clas-ohlson-36-9236-front.jpg" height="200" alt="Front"></a> | <a href="hardware/clas-ohlson-36-9236-back.jpg"><img src="hardware/clas-ohlson-36-9236-back.jpg" height="200" alt="Back"></a> | <a href="hardware/clas-ohlson-36-9236-battery-compartment.jpg"><img src="hardware/clas-ohlson-36-9236-battery-compartment.jpg" height="200" alt="Channel switch"></a> |
| :---: | :---: | :---: | :---: | :---: |
| Package | Back of the package | Front | Back | Channel switch |

## Horisont 193002 (Rusta)

Sold by Rusta as **"Horisont Basic-3, sisä- ja ulkolämpömittari / Inomhus- och utomhustermometer"** (indoor and outdoor
thermometer), item number 193002, model EM3349, made by Horisont Enterprises Ltd Oy. A set of a round display with a clock and
an outdoor sensor without a display.

The sensor looks the same as that of the [Bright 021295](#bright-021295-jula) and the [MTX Basic 86-01355](#mtx-basic-86-01355-motonet), and
sends the same: the [Rubicson protocol](../README.md#rubicson-protocol). List it as `rubicson-XX` to accept it whatever its ID
is after a battery change.

| Observed with two sensors |                                                         |
|---------------------------|---------------------------------------------------------|
| Sends                     | Temperature in steps of 0.1 °C, battery state           |
| Interval                  | 57 s                                                    |
| Channel                   | Always 1. The sensor has no switch and no button        |
| ID                        | `8F` and `CA` at first. **Another one at every start**: `CA` became `A9` and then `ED` when the batteries were replaced |
| Pairing                   | After a battery change in the sensor, taking the batteries out of the display for a moment makes it find the sensor again |
| Low battery               | Reported with two cells of 1.15 V, from the first transmission on. The display shows a battery symbol then |

| From the package and labels |                                          |
|-----------------------------|------------------------------------------|
| Measures                    | Temperature: -40..+70 °C                 |
| Range                       | At most 60 m                             |
| Batteries                   | AAA, 3 V for the display                 |
| Size                        | Sensor 92 x 40 x 23 mm, display 85 mm across and 20.5 mm thick |
| EAN                         | 6416273061510                            |

| <a href="hardware/horisont-193002-package.jpg"><img src="hardware/horisont-193002-package.jpg" height="200" alt="Package"></a> | <a href="hardware/horisont-193002-package-back.jpg"><img src="hardware/horisont-193002-package-back.jpg" height="200" alt="Back of the package"></a> | <a href="hardware/horisont-193002-front.jpg"><img src="hardware/horisont-193002-front.jpg" height="200" alt="Display and sensor"></a> | <a href="hardware/horisont-193002-back.jpg"><img src="hardware/horisont-193002-back.jpg" height="200" alt="Back: display and sensor"></a> |
| :---: | :---: | :---: | :---: |
| Package | Back of the package | Display and sensor | Back: display and sensor |

## Horisont 193006 (Rusta)

Sold by Rusta as **"Lisäanturi / Extra sensor för Horisont Pro-5 sääasemaan / väderstationen"** (extra sensor for the weather
station Horisont Pro-5), made by Horisont Enterprises Ltd Oy.

It uses the [Emax protocol](../README.md#emax-protocol), so its ID is written like `emax-1-47B`.
**List it as `emax-1-XX`**, whichever one is on channel 1, as its ID changes with the batteries.

This is the only one here that shifts the frequency (FSK) instead of switching the carrier on and off. The same radio receives
both kinds.

| Observed with two sensors |                                                                      |
|---------------------------|----------------------------------------------------------------------|
| Sends                     | Temperature in steps of 0.1 °C, humidity, battery state, channel, TX button |
| Interval                  | 69 s on channel 1, 77 s on channel 3. TX sends at once               |
| Channel                   | All three work. The ID stays the same                                |
| ID                        | `47B` and `A05` when new. **`A05` became `37C` when the batteries were replaced** |
| Low battery               | Reported with two cells of 1.285 V, from the first transmission on, and shown on the display. NiMH cells have about this voltage for most of their life |

| From the package and labels |                                                   |
|-----------------------------|---------------------------------------------------|
| Measures                    | Temperature and humidity                          |
| Frequency                   | 433.92 MHz                                        |
| Range                       | At most 100 m                                     |
| Batteries                   | 2 x AA, not included                              |
| Controls                    | Channel switch 1-2-3, TX and °C/°F buttons, in the battery compartment |
| Weather station             | Takes up to three of these                        |

| <a href="hardware/horisont-193006-package.jpg"><img src="hardware/horisont-193006-package.jpg" height="200" alt="Package"></a> | <a href="hardware/horisont-193006-package-back.jpg"><img src="hardware/horisont-193006-package-back.jpg" height="200" alt="Back of the package"></a> | <a href="hardware/horisont-193006-display.jpg"><img src="hardware/horisont-193006-display.jpg" height="200" alt="Display"></a> | <a href="hardware/horisont-193006-front.jpg"><img src="hardware/horisont-193006-front.jpg" height="200" alt="Front"></a> | <a href="hardware/horisont-193006-back.jpg"><img src="hardware/horisont-193006-back.jpg" height="200" alt="Back"></a> | <a href="hardware/horisont-193006-battery-compartment.jpg"><img src="hardware/horisont-193006-battery-compartment.jpg" height="200" alt="Buttons and channel switch"></a> |
| :---: | :---: | :---: | :---: | :---: | :---: |
| Package | Back of the package | Display | Front | Back | Buttons and channel switch |

## MTX Basic 86-01355 (Motonet)

Sold by Motonet as **"Langaton lämpömittari / Trådlös termometer"** (wireless thermometer for indoor and outdoor use) under its
brand MTX Basic. A set of a display and an outdoor sensor without a display.

The sensor uses the [Rubicson protocol](../README.md#rubicson-protocol), so its ID is written like `rubicson-0A`.
List it as `rubicson-XX` to accept it whatever its ID is after a battery change.

| Observed with two sensors |                                                         |
|---------------------------|---------------------------------------------------------|
| Sends                     | Temperature in steps of 0.1 °C, battery state           |
| Interval                  | 57 s                                                    |
| Channel                   | Always 1. The sensor has no switch and no button        |
| ID                        | `0A` and `9B` at first. **Another one at every start**: `9B` became `14` and then `CC` when the batteries were put back. The display that belongs to it keeps showing the last value then |
| Pairing                   | A long press of the button on the front of the display makes it take the first sensor it hears, which can be the wrong one. Press it first, then put the batteries in its sensor |
| Low battery               | Reported with two cells of 1.15 V, from the first transmission on. The display shows a battery symbol then |

| From the package and labels |                                          |
|-----------------------------|------------------------------------------|
| Measures                    | Temperature: -39.9..+59.9 °C             |
| Frequency                   | 433.92 MHz                               |
| Range                       | 60 m                                     |
| Batteries                   | 2 x AAA for each part, not included      |
| Size                        | Sensor 92 x 40 x 23 mm, display 88 x 59 x 23 mm |
| EAN                         | 6438025719739                            |

| <a href="hardware/mtx-86-01355-package.jpg"><img src="hardware/mtx-86-01355-package.jpg" height="200" alt="Package"></a> | <a href="hardware/mtx-86-01355-package-back.jpg"><img src="hardware/mtx-86-01355-package-back.jpg" height="200" alt="Back of the package"></a> | <a href="hardware/mtx-86-01355-package-side.jpg"><img src="hardware/mtx-86-01355-package-side.jpg" height="200" alt="Side of the package"></a> | <a href="hardware/mtx-86-01355-front.jpg"><img src="hardware/mtx-86-01355-front.jpg" height="200" alt="Display and sensor"></a> | <a href="hardware/mtx-86-01355-back.jpg"><img src="hardware/mtx-86-01355-back.jpg" height="200" alt="Back: display and sensor"></a> | <a href="hardware/mtx-86-01355-label.jpg"><img src="hardware/mtx-86-01355-label.jpg" height="200" alt="Label of the display"></a> |
| :---: | :---: | :---: | :---: | :---: | :---: |
| Package | Back of the package | Side of the package | Display and sensor | Back: display and sensor | Label of the display |

## Suomen Lämpömittari 7350

Sold in Finland as **"Langaton lämpömittari / Trådlös termometer"** (wireless thermometer) by Suomen Lämpömittari Oy, and
bought from Verkkokauppa.com. The name Rubicson is not on the package.

A set of a display (Art. No. 7350) and an outdoor sensor without a display (Art. No. 7351). The sensor
uses the [Rubicson protocol](../README.md#rubicson-protocol), so its ID is written like `rubicson-FB`.
List it as `rubicson-XX` to accept it whatever its ID is after a battery change.

The display looks the same as those of the [Bright 021295](#bright-021295-jula) and the
[MTX Basic 86-01355](#mtx-basic-86-01355-motonet), but the sensor is another one, in another case.

| Observed with one sensor |                                                          |
|--------------------------|----------------------------------------------------------|
| Sends                    | Temperature in steps of 0.1 °C, battery state, channel   |
| Interval                 | 57 s                                                     |
| Channel                  | Always 1. The sensor has no switch                       |
| ID                       | **Can change at every start**: `FB` twice, then `79`, `F1`, `71` and `E5` |
| Low battery              | Not reported with two cells of 1.15 V, and the display shows no symbol |

| From the package and labels |                                          |
|-----------------------------|------------------------------------------|
| Measures                    | Temperature: indoors 0..+50 °C, outdoors -30..+60 °C |
| Range                       | At most 50 m in the open                 |
| Batteries                   | 4 x AAA for the set, not included        |
| Labels dated                | 11/2025                                  |
| EAN                         | 6411570073501                            |

| <a href="hardware/suomen-lampomittari-7350-package.jpg"><img src="hardware/suomen-lampomittari-7350-package.jpg" height="200" alt="Package"></a> | <a href="hardware/suomen-lampomittari-7350-package-back.jpg"><img src="hardware/suomen-lampomittari-7350-package-back.jpg" height="200" alt="Back of the package"></a> | <a href="hardware/suomen-lampomittari-7350-front.jpg"><img src="hardware/suomen-lampomittari-7350-front.jpg" height="200" alt="Display and sensor"></a> | <a href="hardware/suomen-lampomittari-7350-back.jpg"><img src="hardware/suomen-lampomittari-7350-back.jpg" height="200" alt="Back: sensor above, display below"></a> |
| :---: | :---: | :---: | :---: |
| Package | Back of the package | Display and sensor | Back: sensor above, display below |
