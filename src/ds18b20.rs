//! DS18B20 data formats. No hardware dependencies.

pub const FAMILY: u8 = 0x28;

pub const CONVERT: u8 = 0x44;
pub const WRITE_SCRATCHPAD: u8 = 0x4E;
pub const READ_SCRATCHPAD: u8 = 0xBE;
/// Configuration register for 12 bits.
pub const RESOLUTION: u8 = 0x7F;
/// The longest a 12-bit conversion takes.
pub const CONVERSION_MS: u64 = 760;

pub type Scratchpad = [u8; 9];

/// Hundredths of a degree Celsius, or why the data is not valid.
pub fn temperature(data: &Scratchpad) -> Result<i16, &'static str> {
    // A bus held low reads as zeros, for which the checksum is right.
    if data.iter().all(|b| *b == 0) {
        return Err("the bus is held low");
    }
    if crc8(&data[..8]) != data[8] {
        return Err("wrong checksum");
    }
    let sixteenths = i32::from(i16::from_le_bytes([data[0], data[1]]));
    if !(-55 * 16..=125 * 16).contains(&sixteenths) {
        return Err("temperature out of range");
    }
    let hundredths = sixteenths * 100;
    Ok(((hundredths + 8 * hundredths.signum()) / 16) as i16)
}

/// Maxim's CRC-8, over the scratchpad and the ROM code.
pub fn crc8(data: &[u8]) -> u8 {
    data.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ byte, |crc, _| crc >> 1 ^ if crc & 1 == 1 { 0x8C } else { 0 })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratchpad(raw: i16) -> Scratchpad {
        let [low, high] = raw.to_le_bytes();
        let mut data = [low, high, 0x4B, 0x46, 0x7F, 0xFF, 0x0C, 0x10, 0];
        data[8] = crc8(&data[..8]);
        data
    }

    #[test]
    fn checksum_matches_known_data() {
        // From the data sheet's application note 27: a ROM code and its CRC.
        assert_eq!(crc8(&[0x02, 0x1C, 0xB8, 0x01, 0x00, 0x00, 0x00]), 0xA2);
    }

    #[test]
    fn temperatures_match_the_data_sheet() {
        for (raw, hundredths) in [
            (0x07D0, 12500),
            (0x0550, 8500),
            (0x0191, 2506),
            (0x00A2, 1013),
            (0x0008, 50),
            (0, 0),
            (-8, -50),
            (-0x00A2, -1013),
            (-0x0191, -2506),
            (-0x0370, -5500),
        ] {
            assert_eq!(temperature(&scratchpad(raw)), Ok(hundredths), "{raw:#x}");
        }
    }

    #[test]
    fn refuses_bad_data() {
        assert!(temperature(&[0; 9]).is_err());
        assert!(temperature(&[0xFF; 9]).is_err());
        assert!(temperature(&scratchpad(0x07D1)).is_err());
        let mut damaged = scratchpad(0x0191);
        damaged[0] ^= 4;
        assert_eq!(temperature(&damaged), Err("wrong checksum"));
    }
}
