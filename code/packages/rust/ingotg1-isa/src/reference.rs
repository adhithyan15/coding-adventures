//! # The golden shaders and their closed-form reference
//!
//! Section 8 of `GPU00-ingot-g1.md` gives six golden shaders S1..S6 and two directed tests
//! T1, T2, each with its source, its bytes and the colour as a **closed-form function** of
//! `(x, y, f)`. This module holds all three for each, and nothing else: [`closed_form`] is a
//! hand-written integer expression per shader (a `match`), **not** a call into the ISA model,
//! so it is an independent oracle for [`crate::step`] and [`crate::interp`].
//!
//! ```text
//!   x = screen_col >> 2   (0..159)      y = screen_row >> 1   (0..239)      f = frame mod 256
//!   colour C = 0..63:  red = C >> 4,  green = (C >> 2) & 3,  blue = C & 3
//! ```
//!
//! | id | colour `C(x, y, f)` |
//! |---|---|
//! | S1 | `48` (red), constant |
//! | S2 | `x mod 64` |
//! | S3 | `63` if `((x XOR y) AND 2) != 0` else `0` |
//! | S4 | `(x XOR y) AND 63` |
//! | S5 | `((x + f) mod 256) >> 2` |
//! | S6 | `48` if `x < 81` else `3` |
//! | T1 | `12` if `x` even else `48` |
//! | T2 | `63` if `14 <= x < 96` else `0` |
//!
//! `x`, `y` and `f` are bytes. The chip only ever shows `x <= 159`, but the model is total, so
//! the closed forms are stated for every byte (the sweeps use `4*g + k` for `g` up to 63).

use crate::assembler::assemble;
use crate::image::ShaderImage;

/// One golden shader or directed test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Golden {
    /// Solid red.
    S1,
    /// `x` ramp.
    S2,
    /// Checkerboard (the divergence-inside-a-group test).
    S3,
    /// XOR pattern.
    S4,
    /// Animated moving ramp.
    S5,
    /// Split with a divergent boundary (the mask demo).
    S6,
    /// `MSET`: two sequential `if`s.
    T1,
    /// Nested compare.
    T2,
}

impl Golden {
    /// All eight, in table order.
    pub const ALL: [Golden; 8] = [
        Golden::S1,
        Golden::S2,
        Golden::S3,
        Golden::S4,
        Golden::S5,
        Golden::S6,
        Golden::T1,
        Golden::T2,
    ];

    /// The name used in the spec (`"S1"` ..).
    pub fn name(self) -> &'static str {
        ["S1", "S2", "S3", "S4", "S5", "S6", "T1", "T2"][self as usize]
    }

    /// The assembly source, exactly as in the spec table (`;` separates instructions).
    pub fn source(self) -> &'static str {
        match self {
            Golden::S1 => "LDI r0,3 ; SWP r0 ; OUT r0 ; END",
            Golden::S2 => "RDS r0,X ; OUT r0 ; END",
            Golden::S3 => {
                "RDS r0,X ; RDS r1,Y ; XOR r0,r1 ; LDI r2,2 ; AND r0,r2 ; LDI r3,0 ; \
                 OUT r3 ; CMPEQ r0,r2 ; NOT r3 ; OUT r3 ; END"
            }
            Golden::S4 => "RDS r0,X ; RDS r1,Y ; XOR r0,r1 ; OUT r0 ; END",
            Golden::S5 => "RDS r0,X ; RDS r1,F ; ADD r0,r1 ; SHR r0 ; SHR r0 ; OUT r0 ; END",
            Golden::S6 => {
                "RDS r0,X ; LDI r1,5 ; SWP r1 ; LDI r2,1 ; OR r1,r2 ; LDI r2,3 ; SWP r2 ; \
                 LDI r3,3 ; CMPLT r0,r1 ; OUT r2 ; MNOT ; OUT r3 ; END"
            }
            Golden::T1 => {
                "RDS r0,X ; LDI r1,1 ; AND r0,r1 ; LDI r2,0 ; LDI r3,3 ; OUT r3 ; \
                 CMPEQ r0,r2 ; LDI r3,12 ; OUT r3 ; MSET ; CMPEQ r0,r1 ; LDI r3,3 ; \
                 SWP r3 ; OUT r3 ; END"
            }
            Golden::T2 => {
                "RDS r0,X ; LDI r1,6 ; SWP r1 ; LDI r2,13 ; LDI r3,0 ; OUT r3 ; \
                 CMPLT r0,r1 ; CMPLT r2,r0 ; NOT r3 ; OUT r3 ; END"
            }
        }
    }

    /// The bytes of section 8, typed in by hand from the spec table (not derived from the
    /// assembler, so the two are an independent check on each other).
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Golden::S1 => &[0x83, 0xC3, 0xE0, 0xFF],
            Golden::S2 => &[0xD0, 0xE0, 0xFF],
            Golden::S3 => &[
                0xD0, 0xD5, 0x51, 0xA2, 0x32, 0xB0, 0xE3, 0x62, 0xCE, 0xE3, 0xFF,
            ],
            Golden::S4 => &[0xD0, 0xD5, 0x51, 0xE0, 0xFF],
            Golden::S5 => &[0xD0, 0xD6, 0x11, 0xC1, 0xC1, 0xE0, 0xFF],
            Golden::S6 => &[
                0xD0, 0x95, 0xC7, 0xA1, 0x46, 0xA3, 0xCB, 0xB3, 0x71, 0xE2, 0xE5, 0xE3, 0xFF,
            ],
            Golden::T1 => &[
                0xD0, 0x91, 0x31, 0xA0, 0xB3, 0xE3, 0x62, 0xBC, 0xE3, 0xE4, 0x61, 0xB3, 0xCF, 0xE3,
                0xFF,
            ],
            Golden::T2 => &[
                0xD0, 0x96, 0xC7, 0xAD, 0xB0, 0xE3, 0x71, 0x78, 0xCE, 0xE3, 0xFF,
            ],
        }
    }

    /// The shader, built from [`Golden::bytes`] (every golden fits in 16 bytes; a test checks
    /// that the result is never the empty fallback).
    pub fn image(self) -> ShaderImage {
        ShaderImage::new(self.bytes()).unwrap_or_default()
    }

    /// The shader, assembled from [`Golden::source`] (same fallback note as [`Golden::image`]).
    pub fn assembled(self) -> ShaderImage {
        assemble(self.source()).unwrap_or_default()
    }
}

/// The colour `C(x, y, f)` of a golden shader, 0..=63. Independent of the ISA model.
pub fn closed_form(g: Golden, x: u8, y: u8, f: u8) -> u8 {
    match g {
        Golden::S1 => 48,
        Golden::S2 => x % 64,
        Golden::S3 => {
            if (x ^ y) & 2 != 0 {
                63
            } else {
                0
            }
        }
        Golden::S4 => (x ^ y) & 63,
        Golden::S5 => x.wrapping_add(f) >> 2,
        Golden::S6 => {
            if x < 81 {
                48
            } else {
                3
            }
        }
        Golden::T1 => {
            if x & 1 == 0 {
                12
            } else {
                48
            }
        }
        Golden::T2 => {
            if (14..96).contains(&x) {
                63
            } else {
                0
            }
        }
    }
}
