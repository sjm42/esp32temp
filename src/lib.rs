//! Hardware-independent parts of the firmware. Host tests: `./test`.

pub mod decoder;
pub mod ds18b20;
pub mod esphome;
pub mod fsk;
pub mod logging;
pub mod publish;
pub mod registry;
pub mod relay;
pub mod sensor;
pub mod settings;
pub mod transmit;

/// Whether an update from version `current` to `candidate` is not a downgrade.
pub fn update_allowed(current: &str, candidate: &str) -> bool {
    let parse = |s: &str| -> Option<[u32; 3]> {
        let mut fields = s.split('.').map(|f| f.parse().ok());
        let version = [fields.next()??, fields.next()??, fields.next()??];
        fields.next().is_none().then_some(version)
    };
    parse(current)
        .zip(parse(candidate))
        .is_some_and(|(old, new)| new >= old)
}

/// RFC 3339 form of a Unix time.
pub fn rfc3339(unix: u64) -> String {
    let (days, s) = (unix / 86_400, unix % 86_400);
    // Days to civil date, after Howard Hinnant. Eras are 400 years, starting on 1 March 0000.
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

/// The reverse of `rfc3339`. Other forms of RFC 3339 are not read.
pub fn unix_time(text: &str) -> Option<u64> {
    let number = |at: std::ops::Range<usize>| text.get(at)?.parse::<u64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    // Days from civil date, after Howard Hinnant.
    let y = year.checked_sub(u64::from(month <= 2))?;
    let (era, yoe) = (y / 400, y % 400);
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day.checked_sub(1)?;
    let days = (era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy).checked_sub(719_468)?;
    let unix = days * 86_400 + number(11..13)? * 3600 + number(14..16)? * 60 + number(17..19)?;
    // Whatever is wrong with it, it does not come out the same.
    (rfc3339(unix) == text).then_some(unix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_only_go_up() {
        assert!(update_allowed("0.2.0", "0.2.0") && update_allowed("0.2.9", "0.10.0"));
        for bad in ["0.1.9", "0.2", "0.2.0.1", "x.2.0", ""] {
            assert!(!update_allowed("0.2.0", bad), "{bad}");
        }
    }

    #[test]
    fn formats_utc() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_709_210_096), "2024-02-29T12:34:56Z");
        assert_eq!(rfc3339(1_798_156_799), "2026-12-24T23:59:59Z");
    }

    #[test]
    fn reads_utc() {
        for unix in (0..5_000_000_000).step_by(12_345_678) {
            assert_eq!(unix_time(&rfc3339(unix)), Some(unix));
        }
        for bad in [
            "",
            "2026-12-24",
            "2026-12-24T23:59:59",
            "2026-12-24T23:59:59+02:00",
            "2026-02-29T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-00-10T00:00:00Z",
            "2026-12-00T00:00:00Z",
            "0000-01-01T00:00:00Z",
            "2026-12-24T24:00:00Z",
            "+026-12-24T23:59:59Z",
            "ääääääääääääääääääää",
        ] {
            assert_eq!(unix_time(bad), None, "{bad}");
        }
    }
}
