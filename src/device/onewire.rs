//! A thin wrapper of ESP-IDF's 1-Wire bus driver, which leaves the timing to the RMT peripheral.
//!
//! The one in esp-idf-hal cannot turn on the internal pull-up.

use std::{marker::PhantomData, ptr::null_mut};

use esp_idf_hal::gpio::AnyIOPin;
use esp_idf_sys::{self as sys, EspError, esp};

const MATCH_ROM: u8 = 0x55;

pub struct Bus<'a> {
    handle: sys::onewire_bus_handle_t,
    _pin: PhantomData<&'a mut AnyIOPin<'static>>,
}

impl<'a> Bus<'a> {
    pub fn new(pin: &'a mut AnyIOPin<'static>) -> Result<Self, EspError> {
        use esp_idf_hal::gpio::Pin;
        let mut config = sys::onewire_bus_config_t {
            bus_gpio_num: i32::from(pin.pin()),
            ..Default::default()
        };
        config.flags.set_en_pull_up(1);
        // The longest read is the scratchpad, 9 bytes.
        let rmt = sys::onewire_bus_rmt_config_t { max_rx_bytes: 10 };
        let mut handle = null_mut();
        esp!(unsafe { sys::onewire_new_bus_rmt(&config, &rmt, &mut handle) })?;
        Ok(Self {
            handle,
            _pin: PhantomData,
        })
    }

    /// The ROM codes of all devices, with the family code in the lowest byte. None if nothing is connected.
    pub fn search(&self) -> Result<Vec<u64>, EspError> {
        let mut search = null_mut();
        esp!(unsafe { sys::onewire_new_device_iter(self.handle, &mut search) })?;
        let mut found = Vec::new();
        let result = loop {
            let mut device = sys::onewire_device_t::default();
            match unsafe { sys::onewire_device_iter_get_next(search, &mut device) } {
                sys::ESP_OK if !found.contains(&device.address) => found.push(device.address),
                sys::ESP_OK => {}
                sys::ESP_ERR_NOT_FOUND => break Ok(found),
                error => break esp!(error).map(|()| found),
            }
        };
        esp!(unsafe { sys::onewire_del_device_iter(search) })?;
        result
    }

    /// Resets the bus and sends a command with its data to one device.
    pub fn send(&self, rom: u64, command: &[u8]) -> Result<(), EspError> {
        esp!(unsafe { sys::onewire_bus_reset(self.handle) })?;
        let mut data = vec![MATCH_ROM];
        data.extend_from_slice(&rom.to_le_bytes());
        data.extend_from_slice(command);
        esp!(unsafe { sys::onewire_bus_write_bytes(self.handle, data.as_ptr(), data.len() as u8) })
    }

    pub fn read<const N: usize>(&self) -> Result<[u8; N], EspError> {
        let mut data = [0; N];
        esp!(unsafe { sys::onewire_bus_read_bytes(self.handle, data.as_mut_ptr(), N) })?;
        Ok(data)
    }
}

impl Drop for Bus<'_> {
    fn drop(&mut self) {
        unsafe { sys::onewire_bus_del(self.handle) };
    }
}
