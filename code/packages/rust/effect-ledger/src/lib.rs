//! # effect-ledger
//!
//! The durable record of an effect that cannot be undone: a label printed, a
//! valve opened. PRN32 section 2 I-1 and DQ05
//! (`code/specs/DQ05-effect-ledger.md`); the code was moved here from
//! `durable-queue`, which now only delivers.
//!
//! Delivery is **at least once**. This crate is what turns it into **at most
//! once, with confirmation, or in doubt**: the consumer asks before every delivery, records
//! `Began` before it acts, and records how that ended.
//!
//! ```text
//!  delivered ──begin──▶ Began ──ended: Confirmed──────────────▶ Done
//!      ▲                  │ ├─ended: Sent──▶ Awaiting ──resolve: Confirm──▶ Done
//!      │ NotStarted,      │ └─ended: Unknown, delivered again, `within`
//!      │ Failed{retry}    ▼      passed or reopen
//!      └──────────────  InDoubt ──resolve: Confirm──▶ Done; Abandon──▶ Dead
//!      └── resolve: Retry (attempt + 1) ──┘
//! ```
//!
//! ## Example
//!
//! ```
//! # use effect_ledger::*;
//! # use record_log::{Geometry, LogLimits, MemoryMedium};
//! # struct NoClock;
//! # struct Counter(u64); // Real code: the operating system's random source.
//! # impl NonceSource for Counter {
//! #     fn nonce(&mut self) -> Option<u64> { self.0 += 1; Some(self.0) }
//! # }
//! # impl TimeSource for NoClock {
//! #     fn mono(&mut self) -> Ticks { Ticks(0) }
//! #     fn wall(&mut self) -> Option<WallSecs> { None }
//! # }
//! # let geometry = Geometry { segments: 25, segment_bytes: 2048, erased: 0xFF, write_unit: 1 };
//! # let limits = LogLimits { max_record: 1024, reserve_segments: 12 };
//! # let config = LedgerConfig { max_entries: 8, max_meta: 16, max_checkpoint: 16, max_attempts: 3,
//! #     max_keys: 16, retention_secs: 200, max_message_age_secs: 100, history: 8 };
//! let mut medium = MemoryMedium::new(geometry);
//! # let mut nonces = Counter(0);
//! let message = Key::new(b"label-7").unwrap();
//! let begin = Begin {
//!     message: message.clone(),
//!     fingerprint: Fingerprint([0; 32]),
//!     scope: Scope::new(b"printer-1").unwrap(),
//!     on_in_doubt: OnInDoubt::Block,
//!     policy_rev: 1,
//!     published: None,
//!     within_secs: None,
//!     confirm_within: None,
//!     meta: b"",
//! };
//! {
//!     let (mut ledger, _) =
//!         Ledger::open(&mut medium, limits, config, Box::new(NoClock), &mut nonces).unwrap();
//!     assert_eq!(ledger.delivered(&message), Ok(Delivered::Begin { attempt: 1 }));
//!     assert!(matches!(ledger.begin(begin), Ok(Begun::Token(_))));
//!     // The process dies here.
//! }
//! let (mut ledger, _) = Ledger::open(&mut medium, limits, config, Box::new(NoClock), &mut nonces).unwrap();
//! // The message comes again: nobody knows whether the effect happened.
//! assert_eq!(ledger.delivered(&message), Ok(Delivered::InDoubt));
//! ```

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate self as effect_ledger;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

mod ledger;
mod record;
mod space;
mod state;
mod types;

#[cfg(test)]
mod fuzz_tests;
#[cfg(test)]
mod harness;
#[cfg(test)]
mod property_tests;
#[cfg(test)]
mod replay_tests;
#[cfg(test)]
mod resolvable_tests;
#[cfg(test)]
mod salvaging;

pub use crate::ledger::Ledger;
pub use crate::types::*;

// The vocabulary of the crates this one is built from, so that a consumer
// needs only one import list.
pub use idempotency_store::{Fingerprint, Key, Outcome};
pub use mono_clock::Ticks;

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
