//! # print-session
//!
//! Drives one job through a dialect and a link and says what is known about
//! the result (spec `code/specs/PRN05-print-session.md`, with the validator
//! gate of `PRN26`).
//!
//! ## The one rule
//!
//! Paper cannot be taken back. So the session draws a line at the **first job
//! byte handed to the link**:
//!
//! ```text
//!   preflight                      | sending and waiting
//!   nothing printed; any failure   | a failure the printer did not report
//!   is a clean Failed              | itself is InDoubt, and nothing is
//!                                  | ever written a second time
//! ```
//!
//! ## Before the line
//!
//! 1. Ask the printer how it is (if the link can be read).
//! 2. Check media and ticket; open every page once for its shape.
//! 3. **Dry run**: encode the whole job into a second-opinion validator,
//!    writing nothing. An encoder bug stops the job here.
//!
//! ## After it
//!
//! Each chunk passes a fresh validator *before* it is written, then the
//! session waits for the printer's own report. Only that report makes a job
//! [`Printed`](printer_model::JobOutcome::Printed); bytes merely accepted are
//! [`Sent`](printer_model::JobOutcome::Sent).
//!
//! A `Session` owns **one link**. After a disconnect it is dead; whoever owns
//! the job builds a new session on a new link, and never resumes.
//!
//! ## No I/O inside
//!
//! The logic is a sans-IO state machine ([`SessionCore`], spec PRN32 section
//! 6): it asks for a write or a read as an *effect* and hears the result as a
//! later *input*. [`SessionMachine`] is that machine with its job, for hosts
//! that may not block; [`Session`] is the same machine driven on the calling
//! thread over a [`device_link::ByteLink`].
//!
//! ## In doubt means silent
//!
//! After an unresolved job no command of any kind is sent, a status query
//! included, until a person answers ([`SessionCore::acknowledge_in_doubt`]). If
//! the printer was then last heard printing, the session only *listens* until
//! it hears it stop.

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

/// A deliberate defect for the negative controls: never true outside this
/// crate's own unit tests.
macro_rules! flawed {
    ($name:ident) => {{
        #[cfg(test)]
        let on = crate::flaws::current().$name;
        #[cfg(not(test))]
        let on = false;
        on
    }};
}

#[cfg(test)]
extern crate self as print_session;
#[cfg(test)]
mod flaws;
#[cfg(test)]
mod property_tests;
#[cfg(test)]
mod toy_printer;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

mod machine;
mod run;
mod session;

use core::time::Duration;

use printer_model::{Doubt, PrinterStatus};

pub use machine::{Command, Event, Input, Lapse, SessionCore, SessionMachine};
pub use session::Session;

/// How long to wait for what. There is no unbounded wait: every loop is also
/// bounded by `max_polls`, so it ends even if the clock stops.
///
/// The defaults suit any dialect. [`SessionConfig::brother_ql`] carries the
/// numbers tried on a QL-800 with the earlier prototype (spec PRN32 section
/// 11.1); no printer has been run with this crate.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SessionConfig {
    /// One status query and its reply.
    pub status: Duration,
    /// Times a status query is written before the printer counts as silent.
    pub status_attempts: u8,
    /// Before a query, leftover replies are read until this long passes with
    /// none,
    pub drain_quiet: Duration,
    /// but never for longer than this.
    pub drain_max: Duration,
    /// One chunk write.
    pub send: Duration,
    /// Each page or copy awaiting its report.
    pub completion: Duration,
    /// After the last page is confirmed, how long to hope for "ready".
    pub tail: Duration,
    /// The whole job, counted from its first byte,
    pub job: Duration,
    /// plus this for every page after the first. A caller's earlier limit
    /// still wins.
    pub job_per_page: Duration,
    /// Pause between empty reads.
    pub poll_pause: Duration,
    /// Reads allowed per wait.
    pub max_polls: u32,
    /// Times a "cooling" report may lengthen a wait and the job limit.
    pub max_extensions: u8,
    /// Failed reads in a row that are tolerated less one: the n-th ends the
    /// wait. A disconnect ends it at once.
    pub read_errors: u8,
    /// Bytes per write, at least `MIN_CHUNK`.
    pub chunk_bytes: usize,
}

impl Default for SessionConfig {
    fn default() -> Self {
        SessionConfig {
            status: Duration::from_secs(5),
            status_attempts: 1,
            drain_quiet: Duration::from_millis(100),
            drain_max: Duration::from_secs(1),
            send: Duration::from_secs(30),
            completion: Duration::from_secs(60),
            tail: Duration::from_millis(500),
            job: Duration::from_secs(30),
            job_per_page: Duration::from_secs(10),
            poll_pause: Duration::from_millis(20),
            max_polls: 10_000,
            max_extensions: 5,
            read_errors: 5,
            chunk_bytes: 16 * 1024,
        }
    }
}

impl SessionConfig {
    /// The preset for a Brother QL over USB: three status queries
    /// of one second, 4 KiB chunks, and no extension for cooling.
    pub fn brother_ql() -> Self {
        SessionConfig {
            status: Duration::from_secs(1),
            status_attempts: 3,
            poll_pause: Duration::from_millis(10),
            max_extensions: 0,
            chunk_bytes: 4096,
            ..SessionConfig::default()
        }
    }
}

/// What happened to the last job, for logs and the queue.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct JobDetail {
    pub pages_completed: u32,
    /// Bytes of whole chunks the link accepted.
    pub bytes_accepted: u64,
    pub last_status: Option<PrinterStatus>,
    pub doubt: Option<Doubt>,
}

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
