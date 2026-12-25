//! The supported boards: which pin does what.

use esp_idf_hal::gpio::{AnyIOPin, AnyInputPin, AnyOutputPin, Pin, Pins};

/// Same wiring of the CC1101 as in esp32multical21. GDO2 is not connected.
pub struct RadioPins {
    pub sck: AnyIOPin<'static>,
    pub mosi: AnyIOPin<'static>,
    pub miso: AnyIOPin<'static>,
    pub cs: AnyIOPin<'static>,
    pub gdo0: AnyIOPin<'static>,
}

pub struct Board {
    pub radio: RadioPins,
    /// For DS18B20 sensors, whether or not there is a radio.
    free: Vec<AnyIOPin<'static>>,
    pub button: AnyInputPin<'static>,
    pub led: AnyOutputPin<'static>,
}

#[cfg(target_arch = "riscv32")]
mod chip {
    pub const NAME: &str = "esp32-c3";
    pub const MODEL: &str = "ESP32-C3";
    /// WeAct ESP32-C3 and others
    pub const LED_ON_LOW: bool = true;
    pub const NOT_WIRED: [i32; 0] = [];
}

#[cfg(target_arch = "xtensa")]
mod chip {
    pub const NAME: &str = "esp32dev";
    pub const MODEL: &str = "ESP32";
    pub const LED_ON_LOW: bool = false;
    /// GPIO5 selects how the chip starts.
    pub const NOT_WIRED: [i32; 1] = [5];
}

pub use chip::{LED_ON_LOW, MODEL, NAME};

impl Board {
    #[cfg(target_arch = "riscv32")]
    pub fn new(pins: Pins) -> Self {
        Self {
            radio: RadioPins {
                sck: pins.gpio4.degrade_input_output(),
                mosi: pins.gpio6.degrade_input_output(),
                miso: pins.gpio5.degrade_input_output(),
                cs: pins.gpio7.degrade_input_output(),
                gdo0: pins.gpio10.degrade_input_output(),
            },
            free: vec![
                pins.gpio0.degrade_input_output(),
                pins.gpio1.degrade_input_output(),
                pins.gpio2.degrade_input_output(),
                pins.gpio3.degrade_input_output(),
            ],
            button: pins.gpio9.degrade_input(),
            led: pins.gpio8.degrade_output(),
        }
    }

    #[cfg(target_arch = "xtensa")]
    pub fn new(pins: Pins) -> Self {
        Self {
            radio: RadioPins {
                sck: pins.gpio18.degrade_input_output(),
                mosi: pins.gpio23.degrade_input_output(),
                miso: pins.gpio19.degrade_input_output(),
                cs: pins.gpio5.degrade_input_output(),
                gdo0: pins.gpio4.degrade_input_output(),
            },
            free: vec![
                pins.gpio21.degrade_input_output(),
                pins.gpio22.degrade_input_output(),
                pins.gpio25.degrade_input_output(),
                pins.gpio26.degrade_input_output(),
                pins.gpio27.degrade_input_output(),
                pins.gpio32.degrade_input_output(),
                pins.gpio33.degrade_input_output(),
            ],
            button: pins.gpio0.degrade_input(),
            led: pins.gpio2.degrade_output(),
        }
    }

    /// Takes the pins to search for wired sensors.
    pub fn wired_pins(&mut self) -> Vec<AnyIOPin<'static>> {
        std::mem::take(&mut self.free)
    }
}

impl RadioPins {
    /// Without a radio its pins are searched for wired sensors too.
    pub fn into_wired(self) -> impl Iterator<Item = AnyIOPin<'static>> {
        [self.sck, self.mosi, self.miso, self.cs, self.gdo0]
            .into_iter()
            .filter(|pin| !chip::NOT_WIRED.contains(&i32::from(pin.pin())))
    }
}
