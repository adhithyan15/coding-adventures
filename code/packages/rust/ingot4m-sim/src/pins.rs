//! # Pins: what comes in, what goes out, and the record of both
//!
//! ## The two-flop synchroniser (ING04 section 3.5)
//!
//! A button is not timed to the chip's clock, so each input pin passes two flip-flops before
//! the core can see it. The model keeps both stages:
//!
//! ```text
//!   pin ---> [ stage 1 ] ---> [ stage 2 ] ---> what the core reads
//!                  clock edge      clock edge
//!
//!   clock:          n      n+1    n+2
//!   pin changes     ^
//!   core sees it                  ^      two clocks late
//! ```
//!
//! A lock-step harness that drives the synchronised value directly uses
//! [`InputSync::Direct`], where the core sees the pin at once.

/// How input pins reach the core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InputSync {
    /// Two flip-flops, as the Ingot-4M wrapper has them.
    #[default]
    TwoFlop,
    /// No delay: for a harness that drives the synchronised value itself.
    Direct,
}

/// A group of pins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pin {
    /// The 4-bit input port read by `RDR`.
    RdrInput,
    /// The `TEST` input, one bit, sampled by `JCN`.
    TestInput,
    /// The 4-bit output latch written by `WRR`.
    RomPortOut,
    /// The 4-bit output latch written by `WMP`.
    RamPortOut,
}

/// One change of one pin group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinChange {
    /// Clock edges completed when the change happened. An output latched by the first
    /// instruction of a one-byte program is logged at clock 1; an input set before the first
    /// step is logged at clock 0.
    pub clock: u64,
    /// Which pins.
    pub pin: Pin,
    /// The value before.
    pub from: u8,
    /// The value after.
    pub to: u8,
}

/// The most changes the log holds. Later ones are counted, not stored, so a program that
/// blinks for ever cannot exhaust memory.
pub const PIN_LOG_CAPACITY: usize = 65_536;

/// The pin-change log.
#[derive(Debug, Clone, Default)]
pub(crate) struct PinLog {
    pub(crate) changes: Vec<PinChange>,
    pub(crate) dropped: u64,
}

impl PinLog {
    /// Record a change. Writing the value already there is not a change.
    pub(crate) fn note(&mut self, clock: u64, pin: Pin, from: u8, to: u8) {
        if from == to {
            return;
        }
        if self.changes.len() < PIN_LOG_CAPACITY {
            self.changes.push(PinChange {
                clock,
                pin,
                from,
                to,
            });
        } else {
            self.dropped = self.dropped.saturating_add(1);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.changes.clear();
        self.dropped = 0;
    }
}

/// One input group with its two synchroniser flops.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Synced {
    pub(crate) pin: u8,
    stage1: u8,
    stage2: u8,
}

impl Synced {
    /// Power-on: the pin has been steady, so both flops already hold its value.
    pub(crate) fn steady(value: u8) -> Self {
        Synced {
            pin: value,
            stage1: value,
            stage2: value,
        }
    }

    /// What the core reads during the last clock of an instruction that lasts `clocks`
    /// (1 or 2), without advancing anything.
    ///
    /// In clock 1 the core reads stage 2. After one edge, stage 2 holds what stage 1 holds
    /// now, so that is what clock 2 reads.
    pub(crate) fn seen(&self, sync: InputSync, clocks: u8) -> u8 {
        match sync {
            InputSync::Direct => self.pin,
            InputSync::TwoFlop if clocks <= 1 => self.stage2,
            InputSync::TwoFlop => self.stage1,
        }
    }

    /// `clocks` rising edges.
    pub(crate) fn tick(&mut self, clocks: u8) {
        for _ in 0..clocks {
            self.stage2 = self.stage1;
            self.stage1 = self.pin;
        }
    }
}
