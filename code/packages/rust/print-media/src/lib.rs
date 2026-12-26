//! # print-media
//!
//! The vocabulary for what is printed **on**
//! (spec `code/specs/PRN06-print-media.md`): sizes, sheet or roll, die-cut
//! pieces and their shapes, margins, colorants and orientation. It holds no
//! pixels and no device commands.
//!
//! ## One unit, and it is an integer
//!
//! Lengths are [`Hmm`], hundredths of a millimetre, the unit of PWG 5101.1 and
//! of IPP `media-size`. An inch is exactly 2540 of them, so both metric and
//! imperial sizes are whole numbers, and two machines compute the same result.
//!
//! ```
//! use print_media::{Hmm, MediaRequest, standard};
//!
//! // 62 mm at 300 dots per inch.
//! assert_eq!(Hmm(6200).to_px(300), Ok(732));
//!
//! let a4 = standard::iso_a4();
//! assert!(MediaRequest::Size { width: Hmm(21000), length: Some(Hmm(29700)) }.matches(&a4));
//! ```
//!
//! ## Shape is advice
//!
//! A raster is always the bounding rectangle and a device prints whatever is in
//! it. For a round or rounded label, [`Media::safe_area`] tells layout the
//! rectangle that is certainly on the label:
//!
//! ```text
//!   +-----------------+   bounding box (the raster)
//!   |    .-'''''-.    |
//!   |  +-----------+  |   safe area: every corner is inside the ellipse
//!   |  |           |  |
//!   |  +-----------+  |
//!   |    '-.....-'    |
//!   +-----------------+
//! ```

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

// Generated from the manifest and not edited by hand (hence `rustfmt::skip`:
// the file must stay byte-identical to the generator's output).
#[allow(dead_code)]
#[rustfmt::skip]
pub mod capabilities;

mod media;
mod pwg;
mod request;
pub mod standard;
mod units;

pub use media::{
    Colorants, Margins, Media, MediaForm, MediaLength, MediaShape, Orientation, RectHmm, Sides,
};
pub use pwg::parse_pwg_name;
pub use request::{MediaRequest, ResolvedMedia};
pub use units::{Hmm, MediaError, MediaName};

/// Test-only switches, each bringing back one bug. Production always uses
/// [`Switches::SOUND`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Switches {
    pub truncate_px: bool,
    pub short_inch: bool,
    pub inset_one_side: bool,
    pub round_outward: bool,
    pub margins_may_fill: bool,
    pub inches_as_mm: bool,
    pub tolerance_width_only: bool,
}

impl Switches {
    pub(crate) const SOUND: Switches = Switches {
        truncate_px: false,
        short_inch: false,
        inset_one_side: false,
        round_outward: false,
        margins_may_fill: false,
        inches_as_mm: false,
        tolerance_width_only: false,
    };
}

#[cfg(test)]
mod property_tests;

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
