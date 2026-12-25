//! Every console line starts with ESP-IDF's letter for the level and the time: `I (YYYY-MM-DD HH:MM:SS.sss)` in UTC, or
//! `I (up S.sss)` until the clock is set. Everything goes through the `log` crate and not `println!`, which panics when
//! the USB port cannot be written to.

use std::{
    ffi::{CStr, CString, c_char, c_int},
    io::Write,
    sync::{Mutex, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

use esp_idf_svc::sys;
use esp32temp::logging::{Tail, restamp, wall};

use super::app::utc;

/// Longest ESP-IDF line; longer ones are cut.
const LINE_BYTES: usize = 384;

unsafe extern "C" {
    // The C library's, which esp-idf-sys does not bind.
    fn vsnprintf(buffer: *mut c_char, size: usize, format: *const c_char, args: sys::va_list) -> c_int;
}

/// The latest lines, for `GET /api/v1/log`.
static TAIL: Mutex<Tail> = Mutex::new(Tail::new());

/// See `Tail::read`.
pub fn read(position: &mut u64, max: usize) -> Option<Vec<u8>> {
    TAIL.lock().unwrap_or_else(PoisonError::into_inner).read(position, max)
}

fn keep(text: &[u8]) {
    TAIL.lock().unwrap_or_else(PoisonError::into_inner).push(text);
}

/// The calendar time, or the uptime while the clock is not set.
fn time() -> String {
    if utc().is_some()
        && let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH)
    {
        return wall(now.as_millis() as u64);
    }
    let up = unsafe { sys::esp_timer_get_time() } / 1000;
    format!("up {}.{:03}", up / 1000, up % 1000)
}

/// Whether a print call of ESP-IDF starts a line with a time: the prefix that its log version 2 prints on its own, or a
/// whole line as the Wi-Fi libraries print them (`I (%d) %s: …` or `%c (%d) %s:`).
fn stamped(format: &[u8]) -> bool {
    format == b"%s%c %s%s%s%s%s"
        || format.starts_with(b"%c (%")
        || matches!(format, [level, b' ', b'(', b'%', ..] if b"EWIDV".contains(level))
}

/// Takes ESP-IDF's log output. It arrives in pieces, and only those that start a line get a new time.
unsafe extern "C" fn print(format: *const c_char, args: sys::va_list) -> c_int {
    if format.is_null() {
        return 0;
    }
    let starts_line = stamped(unsafe { CStr::from_ptr(format) }.to_bytes());
    let mut line = vec![0u8; LINE_BYTES];
    let n = unsafe { vsnprintf(line.as_mut_ptr().cast(), LINE_BYTES, format, args) };
    let Ok(length) = usize::try_from(n) else { return n };
    line.truncate(length.min(LINE_BYTES - 1));
    if length >= LINE_BYTES {
        line.push(b'\n');
    }
    if starts_line && let Some(new) = restamp(&line, &time()) {
        line = new;
    }
    keep(&line);
    if let Ok(line) = CString::new(line) {
        unsafe { sys::printf(c"%s".as_ptr(), line.as_ptr()) };
    }
    n
}

/// Rust's log records in ESP-IDF's layout and with its levels per tag.
struct Logger;

impl log::Log for Logger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        // A dozen lines for each check of the gateway, and one for each look at the update slots.
        let chatty = matches!(metadata.target(), "esp_idf_svc::ping" | "esp_idf_svc::ota");
        if chatty && metadata.level() > log::Level::Warn {
            return false;
        }
        CString::new(metadata.target()).map_or(true, |tag| {
            metadata.level() as u32 <= unsafe { sys::esp_log_level_get(tag.as_ptr()) }
        })
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let level = match record.level() {
            log::Level::Error => 'E',
            log::Level::Warn => 'W',
            log::Level::Info => 'I',
            log::Level::Debug => 'D',
            log::Level::Trace => 'V',
        };
        let target = record.target();
        let tag = target.strip_prefix("esp32temp::device::").unwrap_or(target);
        let line = format!("{level} ({}) {tag}: {}\n", time(), record.args());
        keep(line.as_bytes());
        // Nobody may be reading.
        let _ = std::io::stdout().write_all(line.as_bytes());
    }

    fn flush(&self) {}
}

/// Takes over the log output of Rust and ESP-IDF. Call first in `main`.
pub fn install() {
    unsafe { sys::esp_log_set_vprintf(Some(print)) };
    if log::set_logger(&Logger).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}
