//! A fixed table of common sizes.
//!
//! The sheets carry their PWG names; the unit tests check that each name parses
//! back to the size stated here.

use crate::media::{Colorants, Margins, Media, MediaForm, MediaLength, MediaShape};
use crate::units::{Hmm, MediaName};

fn sheet(name: &str, width: u32, length: u32) -> Media {
    Media {
        width: Hmm(width),
        length: MediaLength::Fixed(Hmm(length)),
        form: MediaForm::Sheet,
        shape: MediaShape::Rectangle,
        margins: Margins::default(),
        colorants: Colorants::Black,
        // Every name in this table is in the alphabet.
        name: MediaName::new(name).ok(),
    }
}

/// ISO A4, 210 by 297 mm.
pub fn iso_a4() -> Media {
    sheet("iso_a4_210x297mm", 21_000, 29_700)
}

/// ISO A5, 148 by 210 mm.
pub fn iso_a5() -> Media {
    sheet("iso_a5_148x210mm", 14_800, 21_000)
}

/// ISO A6, 105 by 148 mm.
pub fn iso_a6() -> Media {
    sheet("iso_a6_105x148mm", 10_500, 14_800)
}

/// North American letter, 8.5 by 11 inches.
pub fn na_letter() -> Media {
    sheet("na_letter_8.5x11in", 21_590, 27_940)
}

/// North American legal, 8.5 by 14 inches.
pub fn na_legal() -> Media {
    sheet("na_legal_8.5x14in", 21_590, 35_560)
}

/// A continuous roll without margins, cut anywhere from `min` to `max`.
/// Common widths are 29, 38, 50, 58, 62, 80 and 102 mm.
pub fn continuous_roll(width: Hmm, min: Hmm, max: Hmm) -> Media {
    Media {
        width,
        length: MediaLength::Continuous { min, max },
        form: MediaForm::ContinuousRoll,
        shape: MediaShape::Rectangle,
        margins: Margins::default(),
        colorants: Colorants::Black,
        name: None,
    }
}
