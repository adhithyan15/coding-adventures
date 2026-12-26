//! # image-oracle
//!
//! Is this decoder **right**? Not "does it agree with our encoder", but "does
//! it give the pixels somebody else's decoder gives".
//!
//! ```text
//!                    ┌──────────────────┐   pixels   ┌────────┐
//!   corpus case ───▶ │ CodecUnderTest   │ ─────────▶ │        │
//!        │           └──────────────────┘            │ judge  │──▶ Verdict
//!        │           ┌──────────────────┐   pixels   │        │
//!        └─────────▶ │ ReferenceDecoder │ ─────────▶ │        │
//!                    └──────────────────┘            └────────┘
//! ```
//!
//! Both sides are traits passed in by the caller, so this crate knows no codec
//! and performs no I/O. A reference may be committed pixels
//! ([`CommittedReference`]), an external program (`image-oracle-process`) or,
//! later, a test-only crate that wraps another library.
//!
//! - [`compare`]: exact integer metrics and the one tolerance table.
//! - [`verdict`]: every case ends in exactly one [`Verdict`].
//! - [`pnm`]: a bounded reader of the reference pixel format.
//! - [`relations`]: checks that need no reference at all (M7, M9, determinism).
//! - [`known`]: the list of mismatches that are already being fixed.
//! - [`run`]: drives a whole corpus and reports.

pub mod codec;
pub mod compare;
pub mod known;
pub mod pnm;
pub mod reference;
pub mod relations;
pub mod run;
pub mod verdict;

pub use codec::{CodecUnderTest, Decoded, Refusal};
pub use compare::{compare, tolerance_for, CompareError, Metrics, Tolerance};
pub use known::{KnownError, KnownList, KnownRow};
pub use reference::{CommittedReference, Reference, ReferenceDecoder, ReferenceError};
pub use run::{check_case, check_corpus, CheckKind, Outcome, Report, RunLimits};
pub use verdict::{judge, Verdict};
