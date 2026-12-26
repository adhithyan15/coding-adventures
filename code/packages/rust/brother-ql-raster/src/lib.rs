//! # brother-ql-raster
//!
//! The Brother QL-800 raster dialect
//! (spec `code/specs/PRN04-brother-ql-raster.md`). It sees rows and bytes,
//! never text; it opens no link.
//!
//! ## The job, one line at a time
//!
//! ```text
//!   00 x400 | 1B 40                               once: flush, then reset
//!   1B 69 61 01 | 1B 69 7A <10 bytes>             raster mode; media and line count
//!   1B 69 4D 40 | 1B 69 41 01 | 1B 69 4B 08       cut after each label
//!   1B 69 64 23 00                                feed margin, 35 dots
//!   67 00 5A <90 bytes>   x lines                 one row of 720 heaters
//!   0C (another page follows) or 1A (the end)
//! ```
//!
//! ## The head is mirrored
//!
//! The first bit on the wire is at the **right** edge of the label as a reader
//! sees it. So column `x` of a page lands on stream bit
//! `right_pins + (print_pins - 1 - x)`; on 62 mm tape that is `707 - x`. A
//! wrong sign here prints a mirror image, which is why a fixed asymmetric
//! vector is checked byte by byte in the tests.
//!
//! ## The numbers are passed in
//!
//! Lengths, margins and the most pages of a job come from the
//! [`ModelLimits`] handed to [`Ql800::new`] and [`QlGate`], and the feed
//! margin of a job from the medium it is for. This encoder keeps its own pin
//! table; a model that disagrees with it is refused.
//!
//! ## What is verified on hardware
//!
//! The one-page, one-copy, cut-each-page job on 62 mm continuous tape, and the
//! idle status reply. Multi-page, copies, no-cut, high quality, other widths
//! and error replies are from the reference only.

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

/// A deliberate defect, named in `flaws.rs`, that the unit tests switch on to
/// show that a property would notice it. Outside `cfg(test)` it is `false`.
macro_rules! flawed {
    ($name:ident) => {{
        #[cfg(test)]
        let on = crate::flaws::current().$name;
        #[cfg(not(test))]
        let on = false;
        on
    }};
}

#[cfg(test)]
extern crate std;

// Generated from the manifest and not edited by hand.
#[allow(dead_code)]
#[rustfmt::skip]
pub mod capabilities;

mod dialect;
mod encoder;
#[cfg(test)]
mod flaws;
#[cfg(test)]
mod property_tests;
mod status;

pub use brother_ql_lang::ModelLimits;
pub use dialect::{media_continuous, Compression, Ql800, QlCheck, QlGate};
pub use encoder::QlEncoder;
pub use status::{
    encode_status, idle_status, parse_status, to_printer_status, ErrorSet, LoadedMedia, MediaKind,
    Notification, Phase, QlStatus, StatusError, StatusKind, STATUS_BYTES,
};

pub const USB_VENDOR: u16 = 0x04F9;
pub const USB_PRODUCT_PRINTER: u16 = 0x209B;
/// The "Editor Lite" mode: a USB disk, with no printer interface.
pub const USB_PRODUCT_STORAGE: u16 = 0x209E;

/// Which of the two faces a QL-800 is showing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UsbIdentity {
    Printer,
    /// The user must turn Editor Lite off on the printer.
    StorageMode,
}

pub fn identify(vendor: u16, product: u16) -> Option<UsbIdentity> {
    match (vendor, product) {
        (USB_VENDOR, USB_PRODUCT_PRINTER) => Some(UsbIdentity::Printer),
        (USB_VENDOR, USB_PRODUCT_STORAGE) => Some(UsbIdentity::StorageMode),
        _ => None,
    }
}

/// `(width mm, left pins, print pins, right pins)` for continuous tape. This
/// is the encoder's own table; the validator (`brother-ql-lang`) has its own.
const WIDTHS: [(u8, u16, u16, u16); 6] = [
    (12, 585, 106, 29),
    (29, 408, 306, 6),
    (38, 295, 413, 12),
    (50, 154, 554, 12),
    (54, 130, 590, 0),
    (62, 12, 696, 12),
];

/// The model code a QL-800 puts in every status reply (byte 4). Its siblings
/// (`0x39`, `0x41`) speak nearly the same language and are not driven here.
pub const MODEL_QL800: u8 = 0x38;
/// Bytes in one raster line: 720 pins.
pub const LINE_BYTES: usize = 90;
/// Dots per inch, both ways.
pub const DPI: u16 = 300;

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
