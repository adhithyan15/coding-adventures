//! # credential-store
//!
//! Atomic records on raw flash: the **rotating store** of
//! `code/specs/RAD02-radio-chip-ports.md` section 6.4, for credentials and the
//! counters that travel with them. A power cut at any step leaves the old
//! record or the new one, never neither and never a mix.
//!
//! | Module | Holds |
//! |---|---|
//! | [`flash`] | the `FlashRegion` port, injected by the caller |
//! | [`RotatingStore`] | the store itself: open, write, reset, format, forced reset |
//! | [`attempts`] | the attempt-counts profile |
//! | [`counter`] | the counter-region profile |
//! | [`replay`] | the replay-ceiling table profile |
//! | `provision` (feature `provisioning`) | the re-provisioning tool's API |
//! | `fake`, `conformance` (feature `fake`) | a fault-injecting fake flash; the port's checks |
//!
//! The crate is `no_std`, does not allocate (the fake does) and takes every
//! buffer from its caller. Nothing here has been run on hardware: the
//! guarantees rest on the flash assumptions F1 to F7 of RAD02 6.4.1, which a
//! chip adapter has to confirm.
//!
//! ```
//! use credential_store::fake::FakeFlash;
//! use credential_store::{Config, Opened, RotatingStore, Written};
//! use mono_clock::Wait;
//!
//! let mut flash = FakeFlash::small(3);
//! let config = Config { slots: 3, blocks_per_slot: 1, kind: 1, payload_max: 16, keep_fallback: false };
//! let mut work = [0u8; 128];
//! let mut store = RotatingStore::new(&mut flash, config, &mut work)?;
//! assert_eq!(store.open(Wait::NoWait), Opened::Unformatted);
//! store.format(Wait::NoWait).unwrap();
//! assert_eq!(store.write(b"secret", Wait::NoWait), Ok(Written::Committed { sealed: true }));
//! assert_eq!(store.current(), Some(&b"secret"[..]));
//! # Ok::<(), credential_store::ConfigError>(())
//! ```

#![forbid(unsafe_code)]
#![no_std]

#[cfg(any(test, feature = "fake"))]
extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod attempts;
pub mod capabilities;
#[cfg(feature = "fake")]
pub mod conformance;
pub mod counter;
#[cfg(feature = "fake")]
pub mod fake;
pub mod flash;
mod layout;
mod mutant;
#[cfg(feature = "provisioning")]
pub mod provision;
pub mod replay;
mod store;
pub mod wipe;

#[cfg(test)]
extern crate self as credential_store;
#[cfg(test)]
mod tests;

pub use flash::{FlashError, FlashGeometry, FlashRegion};
pub use layout::{Config, ConfigError, PAIRS_MIN, PAYLOAD_MAX, SLOTS_MAX};
pub use store::{FormatError, Opened, Report, RotatingStore, WriteError, Written};

/// Compiles and runs the README's example with the documentation tests.
#[cfg(all(doctest, feature = "fake"))]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
