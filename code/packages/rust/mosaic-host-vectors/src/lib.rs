//! # Shared test vectors for Mosaic hosts (UI96 section 10)
//!
//! A **vector** is one test case written as data: what to set up, what to do to
//! it, and what must be true afterwards. It contains no code in any language,
//! so the Rust simulator, a fake written in Swift or Kotlin, and a real device
//! can all be asked exactly the same question.
//!
//! ```text
//!   bytes ──parse──▶ Vector ──run──▶ Report (pass / fail / not-live)
//!                                 ▲
//!                     injected Drivers (input, agent) and Clock
//! ```
//!
//! The crate has three parts:
//!
//! * [`schema`]: the typed vector, and the closed vocabularies it may use.
//! * [`parse`]: a bounded parser from JSON text. Vectors can be written by
//!   people from what a device did, so the parser treats them as hostile.
//! * [`run`]: the runner. It owns no platform. Whoever calls it hands it the
//!   drivers and the clock (dependency injection), and it never reports a
//!   pass for something that did not run.
//!
//! ## Every vector is driven twice
//!
//! UI96 section 5.7 asks for each vector to be applied once through simulated
//! input (pointer and keys) and once through the agent surface, with the same
//! result. So the runner has two driver slots of equal standing. Until a mode
//! has a driver it reports [`run::Status::NotLive`], never a pass.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod corpus;
#[cfg(doctest)]
mod growth;
mod marks;
mod names;
pub mod parse;
pub mod run;
pub mod schema;

/// The JSON parser vectors are read with, for drivers that need to convert
/// their own values into [`JsonValue`].
pub use coding_adventures_bounded_json as json;

/// The JSON value type used for payloads, props and arguments. Re-exported so
/// that drivers need not name the parser crate themselves.
pub use coding_adventures_bounded_json::{JsonNumber, JsonValue};
