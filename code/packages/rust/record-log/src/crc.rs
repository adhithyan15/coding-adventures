//! CRC-32 (IEEE): reflected polynomial `0xEDB88320`, initial value and final
//! xor `0xFFFFFFFF`.
//!
//! A CRC is the remainder of dividing the message, read as one enormous
//! binary number, by a fixed polynomial, with xor in place of subtraction. Any
//! single flipped bit, and any run of damaged bits up to 32 long, changes the
//! remainder.
//!
//! Dividing one bit at a time costs eight steps per byte. Because the steps
//! for a byte depend only on the low byte of the running remainder, they can
//! be computed once for all 256 values and looked up afterwards.

const POLYNOMIAL: u32 = 0xEDB8_8320;

/// Eight division steps for every possible low byte, computed at compile time.
pub(crate) const TABLE: [u32; 256] = build_table();

const fn build_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut byte = 0;
    while byte < 256 {
        let mut value = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 1 == 1 {
                (value >> 1) ^ POLYNOMIAL
            } else {
                value >> 1
            };
            bit += 1;
        }
        table[byte] = value;
        byte += 1;
    }
    table
}

/// A CRC computed over data that arrives in pieces.
#[derive(Clone, Copy)]
pub(crate) struct Crc32(u32);

impl Crc32 {
    pub(crate) fn new() -> Self {
        Crc32(0xFFFF_FFFF)
    }

    pub(crate) fn update(mut self, data: &[u8]) -> Self {
        for &byte in data {
            let index = (self.0 ^ u32::from(byte)) & 0xFF;
            self.0 = (self.0 >> 8) ^ TABLE[index as usize];
        }
        self
    }

    pub(crate) fn finish(self) -> u32 {
        !self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The definition, one bit at a time.
    fn bitwise(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (POLYNOMIAL & 0u32.wrapping_sub(crc & 1));
            }
        }
        !crc
    }

    /// Exhaustive over every message of at most two bytes.
    #[test]
    fn table_matches_the_bitwise_definition() {
        let whole = |d: &[u8]| Crc32::new().update(d).finish();
        assert_eq!(whole(&[]), bitwise(&[]));
        for word in 0..=u16::MAX {
            let bytes = word.to_le_bytes();
            assert_eq!(whole(&bytes), bitwise(&bytes));
            assert_eq!(whole(&bytes[..1]), bitwise(&bytes[..1]));
        }
    }

    #[test]
    fn pieces_give_the_same_value_as_the_whole() {
        let pieces = Crc32::new().update(b"1234").update(b"56789").finish();
        assert_eq!(pieces, 0xCBF4_3926);
    }
}
