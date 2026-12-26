//! # idempotency-store
//!
//! Make a retried request happen once
//! (spec `code/specs/IDM00-idempotency-store.md`).
//!
//! ## The problem
//!
//! A client sends "do this" and hears nothing back. Did it happen? The only
//! thing it can do is send it again, and the receiver must be able to tell a
//! repeat from a new request. Think of a cloakroom ticket: handing the same
//! ticket in twice gets the same coat, not a second one, and a different coat
//! cannot be hung on a ticket already in use.
//!
//! So the caller names each request with a [`Key`] and describes it with a
//! [`Fingerprint`] (a digest the caller computes; this crate never hashes).
//! [`Table::decide`] then answers:
//!
//! | current entry | same fingerprint | different fingerprint |
//! |---|---|---|
//! | none | [`Begin::Fresh`] (or [`Begin::Held`]) | the same |
//! | in progress | [`Begin::InProgress`] | [`Begin::Conflict`] |
//! | completed | [`Begin::Replay`] | [`Begin::Conflict`] |
//!
//! [`Begin::Held`] replaces [`Begin::Fresh`] after the store has found that
//! records may be missing, until a person releases each cause:
//! [`Store::clear_torn_hold`] after a torn write,
//! [`Store::clear_salvage_hold`] after a salvage. Only `Fresh` from
//! [`Store::begin`] permits the work.
//!
//! ## Meaning is separate from durability
//!
//! [`Table`] is a pure state machine over [`Op`]s. [`Store`] is a `Table` with
//! its own `record-log`. A composite user (a queue, say) that must "register
//! the key **and** change my own state" atomically embeds `Table` and writes
//! the operation inside its own single log record; two logs would leave a
//! crash window where one happened and the other did not.
//!
//! ## Example
//!
//! ```
//! use idempotency_store::{Begin, Fingerprint, Key, Note, Outcome, Retention, Store};
//! use record_log::{Geometry, LogLimits, MemoryMedium};
//!
//! let geometry = Geometry { segments: 5, segment_bytes: 1024, erased: 0xFF, write_unit: 1 };
//! let limits = LogLimits { max_record: 512, reserve_segments: 2 };
//! let retention = Retention { max_entries: 4, max_completed: 2, max_age: None, min_age: None };
//! let mut medium = MemoryMedium::new(geometry);
//!
//! let key = Key::new(b"request-1").unwrap();
//! let fp = Fingerprint([7; 32]);
//! let mut store = Store::open(&mut medium, limits, retention).unwrap();
//! assert_eq!(store.begin(&key, &fp, Note::empty()).unwrap(), Begin::Fresh);
//! // ... do the work ...
//! let done = Outcome::new(b"ok").unwrap();
//! store.complete(&key, &fp, done.clone(), None).unwrap();
//! drop(store); // "crash"
//!
//! let mut store = Store::open(&mut medium, limits, retention).unwrap();
//! assert_eq!(store.begin(&key, &fp, Note::empty()).unwrap(), Begin::Replay(done));
//! ```
//!
//! ## What it does not promise
//!
//! After a completed key **expires**, a repeat of it is a new request and will
//! happen again. Retention must be longer than the longest retry window.

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

mod codec;
mod store;
mod table;
mod types;

#[cfg(test)]
mod property_tests;

pub use crate::codec::{decode_op, encode_op, OpError, MAX_OP_LEN};
pub use crate::store::{Store, StoreError};
pub use crate::table::{IdemError, Op, Retention, Table};
pub use crate::types::{Begin, Fingerprint, HoldCause, Key, Note, Outcome};

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
