//! # mono-clock
//!
//! Monotonic time for deadlines, leases and retry pacing
//! (spec `code/specs/DIO01-mono-clock.md`).
//!
//! ## Two kinds of clock
//!
//! A *wall clock* answers "what time is it?". The host may correct it at any
//! moment, so it can jump backwards or forwards. A *monotonic clock* answers
//! "how long since some earlier moment?" and never goes backwards. It is the
//! difference between the clock on the wall and a stopwatch.
//!
//! | Question                        | Use                       |
//! |---------------------------------|---------------------------|
//! | has this I/O taken too long?    | [`MonoClock`] (this crate)|
//! | is this worker stuck?           | [`MonoClock`]             |
//! | is this item's due date near?   | a wall source, not this   |
//! | how old is this stored record?  | a wall source, not this   |
//!
//! [`Ticks`] from different runs, or from different clocks, cannot be
//! compared and must never be written to storage: the zero point is arbitrary.
//!
//! ## Injection
//!
//! Reusable code never reads the time by itself. It receives a
//! `&dyn MonoClock` (and, if it must wait, a `&mut dyn Pacer`). Tests pass a
//! `SimClock` (feature `sim`); a program's `main` passes a `StdClock`
//! (feature `std`).
//!
//! ```
//! use core::time::Duration;
//! use mono_clock::{MonoClock, Ticks, Wait};
//!
//! /// A clock stuck at one instant is enough to show the arithmetic.
//! struct Frozen(Ticks);
//! impl MonoClock for Frozen {
//!     fn now(&self) -> Ticks {
//!         self.0
//!     }
//! }
//!
//! let clock = Frozen(Ticks(10));
//! let wait = Wait::after(&clock, Duration::from_micros(5));
//! assert!(wait.may_retry(Ticks(15)));
//! // One extra tick: the reading of 10 may have been nearly 11.
//! assert!(wait.is_expired(Ticks(16)));
//! ```

#![forbid(unsafe_code)]
#![no_std]

#[cfg(feature = "sim")]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

// Generated from the manifest and not edited by hand (hence `rustfmt::skip`:
// the file must stay byte-identical to the generator's output). Its authority
// fields are witnesses that nothing reads yet, hence the allow.
#[allow(dead_code)]
#[rustfmt::skip]
pub mod capabilities;

mod ticks;
pub use ticks::{MonoClock, Pacer, Ticks, Wait};

#[cfg(feature = "sim")]
mod sim;
#[cfg(feature = "sim")]
pub use sim::SimClock;

#[cfg(feature = "std")]
mod host;
#[cfg(feature = "std")]
pub use host::StdClock;

/// Compiles and runs the README's example with the documentation tests.
#[cfg(all(doctest, feature = "sim"))]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
