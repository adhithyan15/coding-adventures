//! # emu-host: the VOS console session loop (VOS-006a)
//!
//! The composer side of the boundary: [`run_session`] pumps a console
//! device until it goes quiet or a pump budget runs out. Only the host
//! binary (the composer) calls it; the verified core never sees these
//! types. A `main` that wires real stdin/stdout arrives with the first
//! real guest (VOS-007) — without a guest to read input or write
//! output, a binary would only demonstrate quiescence, which the tests
//! prove directly.
//!
//! ## Termination
//!
//! One [`pump`](emu_host_console::pump) moves host input into the device
//! and device output to the host. The session repeats it until a pump
//! moves nothing ([`StoppedReason::Quiescent`]) or the budget runs out
//! ([`StoppedReason::PumpLimit`]). Quiescence with a non-empty source is
//! backpressure, not EOF: the device input is full and no guest is
//! reading it. Everything threads by value, so a limited session
//! resumes exactly where it stopped.
//!
//! Class **H** (host orchestration, VOS01 section 1.6): the session
//! loop runs until quiescence, which no constant bounds — it is not a
//! bounded step function, so the component shape rules do not bind it.
//! The [`pump`](emu_host_console::pump) it repeats is the verified
//! component. Written as if they did bind (no `unsafe`, total, by
//! value) except for the unbounded-until-quiet loop itself.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use emu_dev_console::ConsoleState;
use emu_host_console::{pump, ByteSink, ByteSource};

/// Why a session stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoppedReason {
    /// A pump moved nothing: no input taken, no output drained.
    Quiescent,
    /// The pump budget ran out with movement still happening.
    PumpLimit,
}

/// What one session did. Fields are private with getters (VOS02 rule 2,
/// like every other value here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionReport {
    /// Pumps executed, including the final quiescent one.
    pumps: u32,
    /// Why the session stopped.
    stopped: StoppedReason,
}

impl SessionReport {
    /// The report of one session.
    pub const fn new(pumps: u32, stopped: StoppedReason) -> SessionReport {
        SessionReport { pumps, stopped }
    }

    /// Pumps executed, including the final one.
    pub const fn pumps(self) -> u32 {
        self.pumps
    }

    /// Why the session stopped.
    pub const fn stopped(self) -> StoppedReason {
        self.stopped
    }
}

/// Pump a console device until it goes quiet or `max_pumps` pumps run.
/// Returns the device, the source, the sink, and the report; all thread
/// by value, so a [`StoppedReason::PumpLimit`] session resumes by
/// calling again with a fresh budget.
pub fn run_session<Src: ByteSource, Snk: ByteSink>(
    mut state: ConsoleState,
    mut src: Src,
    mut snk: Snk,
    max_pumps: u32,
) -> (ConsoleState, Src, Snk, SessionReport) {
    let mut pumps: u32 = 0;
    loop {
        if pumps >= max_pumps {
            return (
                state,
                src,
                snk,
                SessionReport::new(pumps, StoppedReason::PumpLimit),
            );
        }
        let (next_state, next_src, next_snk, report) = pump(state, src, snk);
        state = next_state;
        src = next_src;
        snk = next_snk;
        pumps = pumps.saturating_add(1);
        // A refusal is never quiet, even with no movement: the defensive
        // refusal arm skips the drain, so output may still be pending.
        // Unreachable today (the pump's room check precedes every feed),
        // but the session is what interprets the flag, so it must not
        // discard it.
        if report.fed() == 0 && report.drained() == 0 && !report.input_refused() {
            return (
                state,
                src,
                snk,
                SessionReport::new(pumps, StoppedReason::Quiescent),
            );
        }
    }
}
