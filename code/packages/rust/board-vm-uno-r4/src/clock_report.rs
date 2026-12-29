//! # What the clock registers say, for a person to read (#24266)
//!
//! When the boot clock check refuses a board, the registers are the
//! evidence. The probe image reports them two ways, both built here.
//!
//! As two lines, over whichever serial link the image has:
//!
//! ```text
//! BVMCLK SCKSCR=00 SCKDIVCR=10000100 OFS1=FFFFCFFF HOCOCR2=20
//! BVMCLK HOCOUTCR=00 LOCOUTCR=00
//! ```
//!
//! Two lines, each within 64 bytes: the last two registers do not fit on the
//! first.
//!
//! And on the LED, for when no link comes up: the same twenty-four hex digits in
//! the same order. A digit is that many short flashes, zero is one long one;
//! a short dark gap separates digits, a long one registers, and the longest
//! ends the report.

use crate::boot_clock::ClockRegisters;

/// Room for [`report_line`].
pub const REPORT_BYTES: usize = 96;
pub const FLASH_MS: u32 = 150;
pub const LONG_FLASH_MS: u32 = 900;
pub const FLASH_GAP_MS: u32 = 250;
pub const DIGIT_GAP_MS: u32 = 1_200;
pub const WORD_GAP_MS: u32 = 2_500;
pub const END_GAP_MS: u32 = 5_000;

/// The six registers as (name, value, hex digits).
fn words(registers: ClockRegisters) -> [(&'static str, u32, u32); 6] {
    [
        ("SCKSCR", u32::from(registers.sckscr), 2),
        ("SCKDIVCR", registers.sckdivcr, 8),
        ("OFS1", registers.ofs1, 8),
        ("HOCOCR2", u32::from(registers.hococr2), 2),
        ("HOCOUTCR", u32::from(registers.hocoutcr), 2),
        ("LOCOUTCR", u32::from(registers.locoutcr), 2),
    ]
}

/// How many of [`words`] go on the first line.
const FIRST_LINE_WORDS: usize = 4;

/// The digits of a word, most significant first.
fn digits(value: u32, count: u32) -> impl Iterator<Item = u8> {
    (0..count)
        .rev()
        .map(move |i| ((value >> (i * 4)) & 0xF) as u8)
}

/// Write the two lines into `out` and return their length.
pub fn report_lines(registers: ClockRegisters, out: &mut [u8; REPORT_BYTES]) -> usize {
    let mut len = 0;
    let mut push = |byte: u8| {
        out[len] = byte;
        len += 1;
    };
    let words = words(registers);
    let (first, second) = words.split_at(FIRST_LINE_WORDS);
    for line in [first, second] {
        b"BVMCLK".iter().for_each(|&b| push(b));
        for &(name, value, count) in line {
            push(b' ');
            name.bytes().for_each(&mut push);
            push(b'=');
            digits(value, count).for_each(|d| push(b"0123456789ABCDEF"[usize::from(d)]));
        }
        push(b'\r');
        push(b'\n');
    }
    len
}

/// Play the registers once: `led(lit, for_ms)` for each step.
pub fn blink_report(registers: ClockRegisters, mut led: impl FnMut(bool, u32)) {
    for (_, value, count) in words(registers) {
        for digit in digits(value, count) {
            let (flashes, lit_ms) = match digit {
                0 => (1, LONG_FLASH_MS),
                n => (n, FLASH_MS),
            };
            for _ in 0..flashes {
                led(true, lit_ms);
                led(false, FLASH_GAP_MS);
            }
            led(false, DIGIT_GAP_MS);
        }
        led(false, WORD_GAP_MS);
    }
    led(false, END_GAP_MS);
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    const SEEN: ClockRegisters = ClockRegisters {
        sckscr: 0x01,
        sckdivcr: 0x1000_0107,
        ofs1: 0xFFFF_CFF3,
        hococr2: 0x28,
        hocoutcr: 0x9C,
        locoutcr: 0x7F,
    };

    #[test]
    fn the_line_carries_all_six_registers() {
        let mut out = [0; REPORT_BYTES];
        let len = report_lines(SEEN, &mut out);
        assert_eq!(
            &out[..len],
            b"BVMCLK SCKSCR=01 SCKDIVCR=10000107 OFS1=FFFFCFF3 HOCOCR2=28\r\n\
              BVMCLK HOCOUTCR=9C LOCOUTCR=7F\r\n"
        );
        assert!(
            out[..len]
                .split_inclusive(|&b| b == b'\n')
                .all(|l| l.len() <= 64),
            "each line in one USB packet"
        );
    }

    /// Read the blinks back as a person would.
    #[test]
    fn the_blinks_spell_the_same_digits() {
        let mut words = Vec::new();
        let (mut word, mut flashes, mut long) = (String::new(), 0u32, false);
        blink_report(SEEN, |lit, ms| match (lit, ms) {
            (true, FLASH_MS) => flashes += 1,
            (true, LONG_FLASH_MS) => long = true,
            (false, DIGIT_GAP_MS) => {
                let digit = if long { 0 } else { flashes };
                word.push(std::format!("{digit:X}").chars().next().unwrap());
                (flashes, long) = (0, false);
            }
            (false, WORD_GAP_MS) => words.push(std::mem::take(&mut word)),
            (false, FLASH_GAP_MS | END_GAP_MS) => {}
            other => panic!("{other:?}"),
        });
        assert_eq!(words, ["01", "10000107", "FFFFCFF3", "28", "9C", "7F"]);
    }
}
