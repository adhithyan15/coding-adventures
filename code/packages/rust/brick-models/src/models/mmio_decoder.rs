//! # The reference model of `mmio-decoder`: the decoder of aligned power-of-two ranges
//!
//! The two decoder bricks are one circuit, so they have one model, `table_decode.rs` (read it for
//! the specification, the three property forms and the wrong models).  This file is what the
//! `mmio-decoder` brick imports, and it lists both files so both are in the receipt's `spec`
//! digest.

pub use super::table_decode::{native, DecodeModel, DecodeTable, Fault, Property};

/// This model file and every other model file it imports, as `(name, text)`.
pub const FILES: &[(&str, &str)] = &[
    ("mmio_decoder.rs", include_str!("mmio_decoder.rs")),
    super::table_decode::FILES[0],
];
