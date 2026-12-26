# Supported hardware

| Device                                                      | Type                               | Status           |
|-------------------------------------------------------------|------------------------------------|------------------|
| DS18B20                                                     | Wired, temperature                 | Supported        |
| Auriol 4-LD5210                                             | 433 MHz, temperature and humidity  | Supported        |
| [Suomen Lämpömittari 7350](#suomen-lämpömittari-7350)       | 433 MHz, temperature               | Supported        |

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
