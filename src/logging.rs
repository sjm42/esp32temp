//! The time at the start of every log line, in the format of hopaganda-relay, and the latest lines for reading them over
//! the network.

use std::collections::VecDeque;

use crate::rfc3339;

/// The end of the log. A reader keeps its own position, the number of bytes logged before it.
#[derive(Default)]
pub struct Tail {
    bytes: VecDeque<u8>,
    written: u64,
}

impl Tail {
    pub const SIZE: usize = 6 * 1024;

    pub const fn new() -> Self {
        Self {
            bytes: VecDeque::new(),
            written: 0,
        }
    }

    pub fn push(&mut self, text: &[u8]) {
        self.written += text.len() as u64;
        let text = &text[text.len().saturating_sub(Self::SIZE)..];
        if self.bytes.capacity() == 0 {
            self.bytes.reserve_exact(Self::SIZE);
        }
        let excess = (self.bytes.len() + text.len()).saturating_sub(Self::SIZE);
        self.bytes.drain(..excess);
        self.bytes.extend(text);
    }

    /// Up to `max` bytes from `position` on, which moves past them. A reader that was too slow is told what it missed.
    pub fn read(&self, position: &mut u64, max: usize) -> Option<Vec<u8>> {
        let oldest = self.written - self.bytes.len() as u64;
        let mut text = Vec::new();
        if *position < oldest {
            // The first read starts at 0, and what was logged before the buffer began is not news.
            if *position > 0 {
                text = format!("\n... {} bytes missed ...\n", oldest - *position).into_bytes();
            }
            *position = oldest;
        }
        let start = (*position - oldest) as usize;
        let count = self.bytes.len().saturating_sub(start).min(max);
        text.extend(self.bytes.iter().skip(start).take(count));
        *position += count as u64;
        (!text.is_empty()).then_some(text)
    }
}

/// `YYYY-MM-DD HH:MM:SS.sss` in UTC for milliseconds since the epoch.
pub fn wall(ms: u64) -> String {
    let time = rfc3339(ms / 1000);
    format!("{}.{:03}", time.replace('T', " ").trim_end_matches('Z'), ms % 1000)
}

/// Replaces the time in the start of an ESP-IDF line, such as `I (1234) tag: `. `None` for other text.
pub fn restamp(line: &[u8], time: &str) -> Option<Vec<u8>> {
    let [level, b' ', b'(', rest @ ..] = line else {
        return None;
    };
    if !b"EWIDV".contains(level) {
        return None;
    }
    // ESP-IDF's own times are short: milliseconds, or a date and time.
    let close = rest.iter().take(32).position(|&b| b == b')')?;
    Some([&line[..3], time.as_bytes(), &rest[close..]].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_wall_time() {
        assert_eq!(wall(1_765_000_000_042), "2025-12-06 05:46:40.042");
        assert_eq!(wall(951_782_400_999), "2000-02-29 00:00:00.999");
    }

    #[test]
    fn tail_keeps_the_end_and_tells_what_was_missed() {
        let (mut tail, mut position) = (Tail::new(), 0);
        assert_eq!(tail.read(&mut position, 100), None);
        tail.push(b"one\ntwo\n");
        assert_eq!(tail.read(&mut position, 4).as_deref(), Some(&b"one\n"[..]));
        assert_eq!(tail.read(&mut position, 100).as_deref(), Some(&b"two\n"[..]));
        assert_eq!(tail.read(&mut position, 100), None);

        tail.push(&[b'x'; Tail::SIZE]);
        tail.push(b"12345");
        let text = tail.read(&mut position, Tail::SIZE).unwrap_or_default();
        assert!(text.starts_with(b"\n... 5 bytes missed ...\nxxx") && text.ends_with(b"x12345"));
        assert_eq!(tail.read(&mut position, 100), None);

        // A new reader gets all there is, without a complaint. A text over the size leaves its end.
        tail.push(&[b'y'; 3 * Tail::SIZE]);
        assert_eq!(tail.read(&mut 0, usize::MAX), Some(vec![b'y'; Tail::SIZE]));
    }

    #[test]
    fn restamps_only_line_starts() {
        let time = "2026-12-18 20:23:58.107";
        let restamp = |line: &str| restamp(line.as_bytes(), time).map(|b| String::from_utf8_lossy(&b).into_owned());
        assert_eq!(
            restamp("I (2277) wifi:mode (sta)\n").as_deref(),
            Some("I (2026-12-18 20:23:58.107) wifi:mode (sta)\n")
        );
        for other in ["Rollback to the previous image.", "X (1) tag: ", "I (no close", "I", ""] {
            assert_eq!(restamp(other), None, "{other}");
        }
    }
}
