//! # gallery-corpus
//!
//! The images the Toy Gallery (IC19) is stressed with, and the rules for
//! reading them.
//!
//! A codec test is only as good as the somebody-else in it. If our encoder
//! writes the file and our decoder reads it, a shared mistake is invisible:
//! that is how a GIF off-by-one survived every round trip. So the corpus is
//! made of files written by **independent** encoders, each paired with the
//! pixels an **independent** decoder read from it, and this crate is only the
//! librarian:
//!
//! ```text
//!   manifest.tsv ──parse──▶ Case { input, reference, digests, size }
//!        │                          │
//!        │                          ▼
//!   ByteStore (injected) ──read, bounded──▶ bytes ──SHA-256 check──▶ user
//! ```
//!
//! It performs no I/O of its own. The caller passes a [`ByteStore`]; the
//! program that binds one to a directory is the composition root.
//!
//! - [`store`]: the one collaborator, and the names it accepts.
//! - [`manifest`]: the bounded manifest parser and digest-checked reads.
//! - [`cases`]: the enumeration of what the corpus must contain.
//! - [`sources`]: the source pictures handed to the independent encoders.
//! - [`gif`]: a hand assembler whose files have closed-form pixels.
//! - [`structure`]: what a file is made of, for coverage of real corpora.
//! - [`archive`]: bounded reading of zips and zip windows.

pub mod archive;
pub mod cases;
pub mod gif;
pub mod manifest;
pub mod sources;
pub mod store;
pub mod structure;

pub use manifest::{Case, CorpusError, Format, Manifest, ManifestError, ManifestLimits, Validity};
pub use store::{check_name, read_bounded, ByteStore, MemoryStore, StoreError};
