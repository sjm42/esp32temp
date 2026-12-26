//! Decoder for sensors that shift the frequency of a steady carrier (FSK). No hardware dependencies.

use crate::decoder::{Bits, Burst, Coding, Span};

/// 11.1 kBaud
const BIT_US: i32 = 90;
/// What comes before each packet, after a run of alternating bits.
const SYNC: u32 = 0xCACA54;
const PACKET_BYTES: usize = 32;
/// Bytes that tell something, all at the start. Only filler is between them and the check byte at the end.
const DATA_BYTES: usize = 8;
const FILLER: u8 = 0xAA;
/// Of the 184 bits of filler. Now and then a pulse is lost when its interrupt is served late. In noise, half would be wrong.
const MAX_WRONG_FILLER: u32 = 10;

/// Finds packets of the Emax protocol. The higher frequency, a high output, is 1.
#[derive(Default)]
pub struct FskDecoder {
    /// From the start of the next span to the middle of the next bit.
    next_us: i32,
    /// The latest bits, the last one in bit 0.
    latest: u32,
    /// Bits received since the sync word, and the bytes they make.
    len: Option<usize>,
    packet: [u8; PACKET_BYTES],
    burst: Burst,
}

impl FskDecoder {
    pub fn push(&mut self, span: Span) {
        // Longer than any run of equal bits: noise, which must not be sampled for long.
        let us = span.us.min(50 * BIT_US as u32) as i32;
        while self.next_us < us {
            self.bit(span.high);
            self.next_us += BIT_US;
        }
        self.next_us -= us;
        // An edge should be half a bit before the next middle. Following only half of the difference keeps a short false
        // pulse from adding or losing a bit.
        self.next_us += (BIT_US / 2 - self.next_us) / 2;
    }

    fn bit(&mut self, bit: bool) {
        self.latest = self.latest << 1 | u32::from(bit);
        let Some(len) = self.len else {
            if self.latest & 0xFF_FFFF == SYNC {
                self.len = Some(0);
            }
            return;
        };
        let len = len + 1;
        self.len = Some(len);
        if len % 8 == 0 {
            self.packet[len / 8 - 1] = self.latest as u8;
        }
        if len == 8 * PACKET_BYTES {
            self.len = None;
            self.end_packet();
        }
    }

    fn end_packet(&mut self) {
        let [data @ .., check] = &self.packet;
        let (data, filler) = data.split_at(DATA_BYTES);
        // So many bits that must be right make one copy enough.
        if filler.iter().map(|b| (b ^ FILLER).count_ones()).sum::<u32>() <= MAX_WRONG_FILLER {
            let value = data.iter().chain([check]).fold(0, |v, b| v << 8 | u128::from(*b));
            self.burst.packets.push(Bits {
                value,
                len: EMAX_BITS,
                coding: Coding::Fsk,
            });
        }
    }

    /// The packets received so far, if any: only those with the right check byte, unless all are wrong.
    pub fn take(&mut self) -> Option<Burst> {
        let mut burst = std::mem::take(&mut self.burst);
        let right = |p: &Bits| p.value as u8 == emax_check((p.value >> 8) as u64);
        if burst.packets.iter().any(right) {
            burst.packets.retain(right);
        }
        (!burst.packets.is_empty()).then_some(burst)
    }
}

/// The data and the check byte, without the filler.
pub const EMAX_BITS: u32 = 8 * (DATA_BYTES as u32 + 1);

/// The sum of all bytes before it less 0x9A, for the sensors that send degrees Celsius. Those that send Fahrenheit do not
/// subtract anything.
pub fn emax_check(data: u64) -> u8 {
    let filler = (PACKET_BYTES - DATA_BYTES - 1) as u8;
    data.to_be_bytes()
        .iter()
        .fold(filler.wrapping_mul(FILLER).wrapping_sub(0x9A), |sum, b| {
            sum.wrapping_add(*b)
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::decoder::{Reading, Reject};

    /// As received from a Horisont 193006, without the filler.
    const CAPTURED: u128 = 0xAA_A147_B1A2_FAA6_1B4C;

    /// The packet as sent: a run of alternating bits, the sync word, the data, the filler and the check byte.
    fn sent(value: u128) -> Vec<bool> {
        let value = value.to_be_bytes();
        let (data, check) = value[7..].split_at(DATA_BYTES);
        let mut bytes = vec![FILLER; 6];
        bytes.extend([0xCA, 0xCA, 0x54]);
        bytes.extend(data);
        bytes.extend([FILLER; PACKET_BYTES - DATA_BYTES - 1]);
        bytes.extend(check);
        bytes.push(FILLER);
        bytes
            .iter()
            .flat_map(|b| (0..8).rev().map(move |i| b >> i & 1 == 1))
            .collect()
    }

    /// As spans that are `longer_us` longer when high and as much shorter when low, for bits of `bit_us`.
    fn spans(bits: &[bool], bit_us: u32, longer_us: i32) -> Vec<Span> {
        bits.chunk_by(|a, b| a == b)
            .map(|run| Span {
                high: run[0],
                us: (run.len() as u32 * bit_us).saturating_add_signed(if run[0] { longer_us } else { -longer_us }),
            })
            .collect()
    }

    fn decode(spans: &[Span]) -> Option<Burst> {
        let mut decoder = FskDecoder::default();
        spans.iter().for_each(|s| decoder.push(*s));
        decoder.take()
    }

    #[test]
    fn accepts_captures_from_an_emax() {
        for (value, temp_x10) in [(CAPTURED, 258), (0xAA_A147_B1A2_FAA7_1B4D, 259)] {
            let burst = decode(&spans(&sent(value).repeat(3), 90, 0)).unwrap();
            let (bits, repeats) = burst.best().unwrap();
            assert_eq!((bits.value, repeats), (value, 3));
            let r = Reading::accept(bits, 1).unwrap();
            assert_eq!(r.sensor().to_string(), "emax-1-47B");
            assert_eq!(
                (r.channel, r.temp_x10, r.humidity, r.battery_ok, r.button),
                (1, temp_x10, Some(27), true, false)
            );
        }
    }

    #[test]
    fn follows_the_bit_clock() {
        for (bit_us, longer_us) in [(88, 0), (92, 0), (90, 35), (90, -35), (91, 25), (89, -25)] {
            let burst = decode(&spans(&sent(CAPTURED), bit_us, longer_us));
            assert_eq!(burst.map(|b| b.packets.len()), Some(1), "{bit_us} {longer_us}");
        }
    }

    #[test]
    fn a_short_false_pulse_does_no_harm() {
        let clean = spans(&sent(CAPTURED), 90, 0);
        for at in 0..clean.len() {
            let Span { high, us } = clean[at];
            let mut noisy = clean.clone();
            // At the start of a bit, not in its middle.
            noisy.splice(
                at..=at,
                [
                    Span { high, us: 10 },
                    Span { high: !high, us: 15 },
                    Span { high, us: us - 25 },
                ],
            );
            assert!(decode(&noisy).is_some(), "span {at}");
        }
    }

    #[test]
    fn refuses_other_packets() {
        // Wrong bits in the filler: a few, then too many.
        let mut bits = sent(CAPTURED);
        for (wrong, found) in [(2, true), (20, false)] {
            (0..wrong).for_each(|i| bits[150 + 7 * i] ^= true);
            assert_eq!(decode(&spans(&bits, 90, 0)).is_some(), found);
        }
        // A wrong bit in the data. One right copy is enough.
        let wrong = sent(CAPTURED ^ 1 << 30);
        let burst = decode(&spans(&wrong.repeat(2), 90, 0)).unwrap();
        assert_eq!(Reading::accept(burst.packets[0], 2), Err(Reject::Checksum));
        let burst = decode(&spans(&[wrong.repeat(2), sent(CAPTURED)].concat(), 90, 0)).unwrap();
        assert_eq!(burst.best().map(|(b, n)| (b.value, n)), Some((CAPTURED, 1)));
    }
}
