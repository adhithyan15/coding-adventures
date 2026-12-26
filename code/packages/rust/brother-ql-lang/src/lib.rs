//! # brother-ql-lang
//!
//! The Brother QL raster language as a table, a validator for print jobs, a
//! typed job with its canonical writer, a printer-side decoder and the 32-byte
//! status reply (spec `code/specs/PRN26-printer-language-parsers.md`,
//! byte tables in `PRN04-brother-ql-raster.md`).
//!
//! It is written from the reference and from bytes observed on a QL-800, and
//! shares nothing with any encoder: it is a second opinion on every job.
//!
//! | Module | For |
//! |---|---|
//! | [`validator`] | accept or refuse one job before it is sent |
//! | [`ast`] | a job as a tree; `parse` and the canonical `write` |
//! | [`decoder`] | what a printer makes of a stream: events and pages |
//! | [`model`] | the per-model numbers, always passed in |
//! | [`status`] | the 32-byte reply |
//! | [`table`] | the command table and order, as data |
//!
//! ```text
//!   00 x400 | 1B 40                                     once per job
//!   1B 69 61 01 | 1B 69 7A <10> | 1B 69 4D f | 1B 69 41 n
//!   1B 69 4B f | 1B 69 64 lo hi                         per page
//!   { 67 00 5A <90 bytes> } x lines
//!   0C (more pages) or 1A (last page)
//! ```
//!
//! ## The one-page view of validation
//!
//! | Rule | |
//! |---|---|
//! | QL-V1 | at least 400 zero bytes, then `ESC @`, first |
//! | QL-V2 | declared line count equals the lines that follow |
//! | QL-V3 | lines are the model's length; pins outside the media's print area are 0 |
//! | QL-V4 | 150 to 11,811 lines per page |
//! | QL-V5 | continuous media, length 0, width known; the loaded tape, if known, is continuous and as wide; if not known, the media type and width are marked valid |
//! | QL-V6 | page field 0 on the first page, 1 after |
//! | QL-V7 | `0C` between pages, `1A` last, nothing after |
//! | QL-V8 | page count equals the expected pages |
//! | QL-V9 | margin 35 to 1500; cut-every only with auto cut |
//! | QL-V10 | no compression, zero line, notify mode or status request |
//! | QL-V11 | no byte outside a command |
//!
//! The numbers above are those of [`ModelLimits::QL_800`]; the validator takes
//! whichever model it is given.
//!
//! Passing means the job is well formed, not that the label says the right
//! thing.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]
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

pub mod ast;
pub mod decoder;
mod flaw;
pub mod model;
pub mod status;
pub mod table;
pub mod validator;

pub use ast::{Job, Page, PrintInfo};
pub use decoder::{DecodeError, DecodeErrorKind, DecodedEvent, DecodedPage, PushError, QlDecoder};
pub use model::{ModelLimits, Tape};
pub use status::{frame_status, parse_status, Status};
pub use table::TABLE;
pub use validator::{Expectations, Loaded, QlValidator};

#[cfg(test)]
extern crate self as brother_ql_lang;
#[cfg(test)]
mod properties;
#[cfg(test)]
mod test_support;

// The README examples are compiled and run with the tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
