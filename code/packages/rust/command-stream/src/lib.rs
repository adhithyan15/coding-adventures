//! # command-stream
//!
//! A parser, validator and encoder for binary formats, driven by tables
//! (spec `code/specs/BIN00-command-stream.md`).
//!
//! ## The idea
//!
//! Most binary formats are a few simple shapes. Instead of writing a new
//! parser, with new bugs, for each one, the format is written down as `const`
//! data and one engine reads it:
//!
//! ```text
//!   Record   [len][type][u16 le][u8 flags]          a layout      (record)
//!   Table    1B 40 | 67 00 n <n bytes> | 1A         prefix + args (stream)
//!   Order    header, then exactly `count` lines     what follows  (order)
//!   Tlv      [len][tag][...] [len][tag][...]        a tree        (tlv)
//! ```
//!
//! ## What the engine promises
//!
//! The input is hostile. For any bytes the engine returns a value or a typed
//! [`Error`] with a byte offset; it does not panic, does not recurse, does not
//! allocate because a header *claims* something is large, and does work in
//! proportion to the input. The lints below make several of these a property
//! of the source rather than a habit: no indexing that can panic, no unchecked
//! arithmetic, no `unwrap`, no `as` casts that silently cut a number short.
//!
//! ```
//! use command_stream::record::{Check, Endian, Field, Record, Value};
//!
//! // A two-field header: a magic byte, then a big-endian length.
//! const HEADER: Record = Record {
//!     name: "header",
//!     fields: &[
//!         Field::u8("magic", Check::Range(0x80, 0x80)),
//!         Field::uint("length", 2, Endian::Big, Check::Range(2, 1024)),
//!     ],
//!     rules: &[],
//! };
//! let values = HEADER.parse_exact(&[0x80, 0x01, 0x00]).unwrap();
//! assert_eq!(values.get(1), Some(&Value::Uint(256)));
//! assert_eq!(HEADER.encode(&values).unwrap(), [0x80, 0x01, 0x00]);
//! assert!(HEADER.parse_exact(&[0x81, 0x01, 0x00]).is_err());
//! ```

#![forbid(unsafe_code)]
#![no_std]
#![cfg_attr(
    not(test),
    deny(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::as_conversions
    )
)]

extern crate alloc;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

mod error;
pub mod listing;
pub mod order;
pub mod record;
pub mod stream;
#[cfg(feature = "testing")]
pub mod testing;
pub mod tlv;
pub mod validate;

pub use error::{Error, ErrorKind};

/// `usize` to `u64` without an `as` cast. It cannot fail on any target Rust
/// supports today; saturating keeps the function total on one where it could.
pub fn widen(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

// The README examples are compiled and run with the tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
