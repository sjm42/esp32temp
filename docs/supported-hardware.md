# Supported hardware

| Device                                                      | Type                               | Status           |
|-------------------------------------------------------------|------------------------------------|------------------|
| DS18B20                                                     | Wired, temperature                 | Supported        |
| Auriol 4-LD5210                                             | 433 MHz, temperature and humidity  | Supported        |
| [Suomen Lämpömittari 7350](#suomen-lämpömittari-7350)       | 433 MHz, temperature               | Supported        |
| [Biltema 84-0820](#biltema-84-0820)                         | 433 MHz, temperature and humidity  | Supported        |
| [Biltema 84-0871](#biltema-84-0871)                         | 433 MHz, temperature and humidity  | Supported        |

Wiring of the DS18B20 and the radio, and the radio protocols, are in the [README](../README.md).

## Suomen Lämpömittari 7350

Sold in Finland as **"Langaton lämpömittari / Trådlös termometer"** (wireless thermometer) by Suomen Lämpömittari Oy. The
name Rubicson is not on the package.

A set of a display (Art. No. 7350) and an outdoor sensor without a display (Art. No. 7351). The sensor
uses the [Rubicson protocol](../README.md#rubicson-protocol), so its ID is written like `rubicson-FB`.

| Observed with one sensor |                                                          |
|--------------------------|----------------------------------------------------------|
| Sends                    | Temperature in steps of 0.1 °C, battery state, channel   |
| Interval                 | 57 s                                                     |
| Channel                  | Always 1. The sensor has no switch                       |
| Low battery              | Not seen yet                                             |

| From the package and labels |                                          |
|-----------------------------|------------------------------------------|
| Measures                    | Temperature: indoors 0..+50 °C, outdoors -30..+60 °C |
| Range                       | At most 50 m in the open                 |
| Batteries                   | 4 x AAA for the set, not included        |
| Labels dated                | 11/2025                                  |
| EAN                         | 6411570073501                            |

| <a href="hardware/suomen-lampomittari-7350-front.jpg"><img src="hardware/suomen-lampomittari-7350-front.jpg" height="200" alt="Display and sensor"></a> | <a href="hardware/suomen-lampomittari-7350-back.jpg"><img src="hardware/suomen-lampomittari-7350-back.jpg" height="200" alt="Back: sensor above, display below"></a> | <a href="hardware/suomen-lampomittari-7350-package.jpg"><img src="hardware/suomen-lampomittari-7350-package.jpg" height="200" alt="Package"></a> | <a href="hardware/suomen-lampomittari-7350-package-back.jpg"><img src="hardware/suomen-lampomittari-7350-package-back.jpg" height="200" alt="Back of the package"></a> |
| :---: | :---: | :---: | :---: |
| Display and sensor | Back: sensor above, display below | Package | Back of the package |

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
| Controls                    | Channel switch 1-3, TX and RESET buttons, behind the battery cover |
| Batch                       | 22/08                                             |

| <a href="hardware/biltema-84-0820-package.jpg"><img src="hardware/biltema-84-0820-package.jpg" height="200" alt="Package"></a> | <a href="hardware/biltema-84-0820-package-back.jpg"><img src="hardware/biltema-84-0820-package-back.jpg" height="200" alt="Back of the package"></a> | <a href="hardware/biltema-84-0820-back.jpg"><img src="hardware/biltema-84-0820-back.jpg" height="200" alt="Back"></a> | <a href="hardware/biltema-84-0820-battery-compartment.jpg"><img src="hardware/biltema-84-0820-battery-compartment.jpg" height="200" alt="Buttons and channel switch"></a> |
| :---: | :---: | :---: | :---: |
| Package | Back of the package | Back | Buttons and channel switch |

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

| <a href="hardware/biltema-84-0871-front.jpg"><img src="hardware/biltema-84-0871-front.jpg" height="200" alt="Front"></a> | <a href="hardware/biltema-84-0871-back.jpg"><img src="hardware/biltema-84-0871-back.jpg" height="200" alt="Back"></a> | <a href="hardware/biltema-84-0871-battery-compartment.jpg"><img src="hardware/biltema-84-0871-battery-compartment.jpg" height="200" alt="Buttons and channel switch"></a> | <a href="hardware/biltema-84-0871-package.jpg"><img src="hardware/biltema-84-0871-package.jpg" height="200" alt="Package"></a> | <a href="hardware/biltema-84-0871-package-back.jpg"><img src="hardware/biltema-84-0871-package-back.jpg" height="200" alt="Back of the package"></a> |
| :---: | :---: | :---: | :---: | :---: |
| Front | Back | Buttons and channel switch | Package | Back of the package |
