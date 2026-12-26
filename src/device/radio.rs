//! CC1101 as a 433 MHz band OOK receiver with the demodulated signal on GDO0.

use cc1101::lowlevel::{
    Cc1101 as LowLevelCc1101,
    registers::{Command, Config, Status},
};
use esp_idf_hal::{
    delay::Ets,
    spi::{SpiDeviceDriver, SpiDriver},
};

const XTAL_HZ: u64 = 26_000_000;
/// The sensor's carrier drifts with temperature: about 434.05 MHz at 24 C and 433.92 MHz in a freezer. The 325 kHz filter
/// around this frequency covers both.
pub const CENTER_HZ: u32 = 433_950_000;

const MARC_IDLE: u8 = 0x01;
const MARC_RX: u8 = 0x0D;

const PROFILE: &[(Config, u8)] = &[
    (Config::IOCFG2, 0x2E),   // not connected: high impedance
    (Config::IOCFG0, 0x0D),   // asynchronous serial data
    (Config::FIFOTHR, 0x47),  // ADC retention, for bandwidths up to 325 kHz
    (Config::PKTCTRL1, 0x00), // no address check
    (Config::PKTCTRL0, 0x32), // asynchronous serial mode, infinite length
    (Config::FSCTRL1, 0x08),  // IF 203 kHz, above half the filter bandwidth
    (Config::FSCTRL0, 0x00),
    (Config::FREQ2, 0x10), // 433.92 MHz, replaced by `receive`
    (Config::FREQ1, 0xB0),
    (Config::FREQ0, 0x71),
    (Config::MDMCFG4, 0x57), // 325 kHz bandwidth, 4.8 kBaud: about 2.4 symbols per 500 us pulse
    (Config::MDMCFG3, 0x83),
    (Config::MDMCFG2, 0x30), // ASK/OOK, no sync word
    (Config::MDMCFG1, 0x22),
    (Config::MDMCFG0, 0xF8),
    (Config::MCSM1, 0x0C), // stay in RX
    (Config::MCSM0, 0x18), // calibrate when going from IDLE to RX
    (Config::FOCCFG, 0x16),
    (Config::AGCCTRL2, 0x04), // all gain settings allowed, 33 dB target amplitude
    (Config::AGCCTRL1, 0x00),
    (Config::AGCCTRL0, 0x92), // 12 dB OOK decision boundary
    (Config::FREND1, 0xB6),
    (Config::FSCAL3, 0xE9),
    (Config::FSCAL2, 0x2A),
    (Config::FSCAL1, 0x00),
    (Config::FSCAL0, 0x1F),
    (Config::TEST2, 0x81),
    (Config::TEST1, 0x35),
    (Config::TEST0, 0x09),
];

/// What differs for FSK sensors: they send 11.1 kBaud.
const FSK: &[(Config, u8)] = &[
    (Config::MDMCFG4, 0x58), // 325 kHz bandwidth, 11.1 kBaud
    (Config::MDMCFG3, 0xC0),
    (Config::MDMCFG2, 0x00), // 2-FSK, no sync word
    (Config::DEVIATN, 0x47), // 47.6 kHz
    (Config::AGCCTRL2, 0x43),
    (Config::AGCCTRL1, 0x40),
    (Config::AGCCTRL0, 0x91),
];

pub struct Radio<'a> {
    spi: SpiDeviceDriver<'a, &'a SpiDriver<'a>>,
}

impl<'a> Radio<'a> {
    pub fn new(spi: SpiDeviceDriver<'a, &'a SpiDriver<'a>>) -> Self {
        Self { spi }
    }

    /// Resets and configures the chip, then starts receiving.
    pub fn start(&mut self) -> anyhow::Result<()> {
        self.strobe(Command::SRES)?;
        Ets::delay_us(2000);
        let (part, version) = (self.status(Status::PARTNUM)?, self.status(Status::VERSION)?);
        log::info!("CC1101: PARTNUM=0x{part:02X} VERSION=0x{version:02X}");
        anyhow::ensure!(!matches!(version, 0x00 | 0xFF), "no CC1101 answers on SPI");
        for &(register, value) in PROFILE {
            self.write(register, value)?;
        }
        for &(register, value) in PROFILE {
            // Calibration has not run yet, so even the FSCAL registers still read back as written.
            let got = LowLevelCc1101::new(&mut self.spi)?.read_register(register)?;
            anyhow::ensure!(
                got == value,
                "CC1101 {register:?} reads 0x{got:02X}, wrote 0x{value:02X}"
            );
        }
        self.receive(CENTER_HZ)?;
        log::info!("CC1101: {} registers verified, receiving", PROFILE.len());
        Ok(())
    }

    /// Tunes, calibrates and returns once the receiver runs. Takes about 1 ms.
    pub fn receive(&mut self, hz: u32) -> anyhow::Result<()> {
        self.strobe(Command::SIDLE)?;
        self.wait_for(MARC_IDLE)?;
        let word = ((u64::from(hz) << 16) + XTAL_HZ / 2) / XTAL_HZ;
        self.write(Config::FREQ2, (word >> 16) as u8)?;
        self.write(Config::FREQ1, (word >> 8) as u8)?;
        self.write(Config::FREQ0, word as u8)?;
        self.strobe(Command::SRX)?;
        self.wait_for(MARC_RX)
    }

    /// Switches between FSK and OOK, then receives.
    pub fn modulation(&mut self, fsk: bool) -> anyhow::Result<()> {
        self.strobe(Command::SIDLE)?;
        self.wait_for(MARC_IDLE)?;
        for &(register, value) in FSK {
            let ook = PROFILE.iter().find(|(r, _)| *r == register).map_or(0x47, |(_, v)| *v);
            self.write(register, if fsk { value } else { ook })?;
        }
        self.receive(CENTER_HZ)
    }

    pub fn rssi_dbm(&mut self) -> anyhow::Result<i16> {
        Ok(i16::from(self.status(Status::RSSI)? as i8) / 2 - 74)
    }

    fn wait_for(&mut self, state: u8) -> anyhow::Result<()> {
        for _ in 0..200 {
            if self.status(Status::MARCSTATE)? & 0x1F == state {
                return Ok(());
            }
            Ets::delay_us(20);
        }
        anyhow::bail!("CC1101 did not reach state 0x{state:02X}")
    }

    fn strobe(&mut self, command: Command) -> anyhow::Result<()> {
        Ok(LowLevelCc1101::new(&mut self.spi)?.write_strobe(command)?)
    }

    fn write(&mut self, register: Config, value: u8) -> anyhow::Result<()> {
        Ok(LowLevelCc1101::new(&mut self.spi)?.write_register(register, value)?)
    }

    fn status(&mut self, register: Status) -> anyhow::Result<u8> {
        Ok(LowLevelCc1101::new(&mut self.spi)?.read_register(register)?)
    }
}
