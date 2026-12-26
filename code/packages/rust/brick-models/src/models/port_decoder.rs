//! # The reference model of `port-decoder`: the decoder whose every record is one port
//!
//! The two decoder bricks are one circuit, so they have one model, `table_decode.rs` (read it for
//! the specification, the three property forms and the wrong models).  This file is what the
//! `port-decoder` brick imports, and it lists both files so both are in the receipt's `spec`
//! digest.

pub use super::table_decode::{native, DecodeModel, DecodeTable, Fault, Property};

/// This model file and every other model file it imports, as `(name, text)`.
pub const FILES: &[(&str, &str)] = &[
    ("port_decoder.rs", include_str!("port_decoder.rs")),
    super::table_decode::FILES[0],
];
