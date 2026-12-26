//! DIO09: the box and its printers as bitsets, for a metered heartbeat and a
//! local status poll.
//!
//! ## Zero means "not reported"
//!
//! A 0 bit never proves anything. Good conditions have their own **positive**
//! bits (`HEALTHY`, `CONNECTED`, `READY`), so silence reads as not good.
//!
//! ## The frame
//!
//! ```text
//!   0      1 .. 5        5        then per printer, 6 bytes
//!   ┌─────┬─────────────┬───┐     ┌──────┬──────────────┬─────┐
//!   │ fmt │ system word │ N │     │ slot │ printer word │ age │
//!   └─────┴─────────────┴───┘     └──────┴──────────────┴─────┘
//!   fmt: bits 0..6 version (1), bit 7 delta.   size = 6 + 6·N, N <= 8
//! ```
//!
//! One printer is 12 bytes. A frame carries no seal: it must travel inside a
//! channel that authenticates it (DIO08).

use alloc::vec::Vec;

use crate::status::{DeviceState, PrinterStatus, ReasonKind, Severity};
use crate::Switches;

const VERSION: u8 = 1;
const DELTA: u8 = 0x80;
/// The most printers one frame holds.
pub const MAX_PRINTERS: usize = 8;

/// The system word. Unnamed bits are reserved.
pub mod system {
    /// The service accepts work and its worker makes progress.
    pub const HEALTHY: u32 = 1 << 0;
    /// No journal write has failed in this process.
    pub const JOURNAL_OK: u32 = 1 << 1;
    /// Free space was checked and suffices.
    pub const DISK_OK: u32 = 1 << 2;
    /// Free space was checked and is low.
    pub const DISK_LOW: u32 = 1 << 3;
    /// The wall clock is synchronised.
    pub const CLOCK_SYNCED: u32 = 1 << 4;
    /// A watchdog will restart a hung service.
    pub const WATCHDOG_ARMED: u32 = 1 << 5;
    /// The three bits of the bearer number.
    pub const BEARER: u32 = 7 << 6;
    /// The bearer is metered.
    pub const METERED: u32 = 1 << 9;
    /// The data budget is being conserved.
    pub const BUDGET_LOW: u32 = 1 << 10;
    /// The data budget is used up.
    pub const BUDGET_EXHAUSTED: u32 = 1 << 11;
    /// At least one job is in doubt.
    pub const JOB_IN_DOUBT: u32 = 1 << 12;
    /// Too many jobs await confirmation.
    pub const CONFIRM_BACKLOG: u32 = 1 << 13;
    /// Too many unfinished jobs.
    pub const QUEUE_BACKLOG: u32 = 1 << 14;
    /// Restarted, and nobody has acknowledged it yet.
    pub const REBOOTED: u32 = 1 << 15;
    /// The journal is ahead of the server.
    pub const SYNC_BEHIND: u32 = 1 << 16;
    /// Running in a reduced mode.
    pub const DEGRADED: u32 = 1 << 17;
    /// Every bit with a meaning in version 1.
    pub const KNOWN: u32 = (1 << 18) - 1;

    /// Names by bit number; the bearer's three bits share one.
    pub const NAMES: [&str; 18] = [
        "HEALTHY",
        "JOURNAL_OK",
        "DISK_OK",
        "DISK_LOW",
        "CLOCK_SYNCED",
        "WATCHDOG_ARMED",
        "BEARER",
        "BEARER",
        "BEARER",
        "METERED",
        "BUDGET_LOW",
        "BUDGET_EXHAUSTED",
        "JOB_IN_DOUBT",
        "CONFIRM_BACKLOG",
        "QUEUE_BACKLOG",
        "REBOOTED",
        "SYNC_BEHIND",
        "DEGRADED",
    ];

    /// The bearer number of a word; 7 is reserved and reads as 0 (unknown).
    pub fn bearer(word: u32) -> u8 {
        match ((word & BEARER) >> 6) as u8 {
            7 => 0,
            n => n,
        }
    }
}

/// The printer word. Unnamed bits are reserved.
pub mod printer {
    /// The device is present.
    pub const CONNECTED: u32 = 1 << 0;
    /// Idle and able to take a job.
    pub const READY: u32 = 1 << 1;
    /// A job is at the printer.
    pub const PRINTING: u32 = 1 << 2;
    /// A cover is open.
    pub const COVER_OPEN: u32 = 1 << 3;
    /// Nothing loaded.
    pub const NO_MEDIA: u32 = 1 << 4;
    /// The stock ran out.
    pub const MEDIA_END: u32 = 1 << 5;
    /// The wrong media.
    pub const MEDIA_MISMATCH: u32 = 1 << 6;
    /// Cutter jam.
    pub const CUTTER_JAM: u32 = 1 << 7;
    /// Too hot, or cooling.
    pub const OVERHEAT: u32 = 1 << 8;
    /// Media cannot be fed.
    pub const FEED_ERROR: u32 = 1 << 9;
    /// Communication trouble.
    pub const TRANSMISSION_ERROR: u32 = 1 << 10;
    /// Off or asleep.
    pub const POWER_OFF: u32 = 1 << 11;
    /// No supported model or dialect.
    pub const UNKNOWN_MODEL: u32 = 1 << 12;
    /// The status is old or was never read.
    pub const STALE: u32 = 1 << 13;
    /// Held by another user or process.
    pub const BUSY: u32 = 1 << 14;
    /// System, fan, supply and the like.
    pub const HARDWARE_FAULT: u32 = 1 << 15;
    /// The printer's buffer overflowed.
    pub const BUFFER_FULL: u32 = 1 << 16;
    /// Any condition with no bit above.
    pub const OTHER_FAULT: u32 = 1 << 17;
    /// The device is in a mode that cannot print.
    pub const WRONG_MODE: u32 = 1 << 18;
    /// Every bit with a meaning in version 1.
    pub const KNOWN: u32 = (1 << 19) - 1;
    /// The bits that say something is wrong.
    pub const FAULTS: u32 = KNOWN & !(CONNECTED | READY | PRINTING | STALE);

    /// Names by bit number.
    pub const NAMES: [&str; 19] = [
        "CONNECTED",
        "READY",
        "PRINTING",
        "COVER_OPEN",
        "NO_MEDIA",
        "MEDIA_END",
        "MEDIA_MISMATCH",
        "CUTTER_JAM",
        "OVERHEAT",
        "FEED_ERROR",
        "TRANSMISSION_ERROR",
        "POWER_OFF",
        "UNKNOWN_MODEL",
        "STALE",
        "BUSY",
        "HARDWARE_FAULT",
        "BUFFER_FULL",
        "OTHER_FAULT",
        "WRONG_MODE",
    ];
}

/// What the sender knows about one printer, from which its word is derived.
#[derive(Clone, Copy, Debug, Default)]
pub struct Observed<'a> {
    /// The device is present.
    pub connected: bool,
    /// The box has a job at this printer.
    pub job_at_printer: bool,
    /// The status is older than the staleness bound.
    pub stale: bool,
    /// No driver knows this device.
    pub unknown_model: bool,
    /// The device is in a mode that cannot print.
    pub wrong_mode: bool,
    /// The last status read, if any was.
    pub status: Option<&'a PrinterStatus>,
}

/// The fault bit of one reason, or 0 if it does not count as a fault.
///
/// A condition with its own bit counts from `Warning` up; one without sets
/// `OTHER_FAULT` only when it is an `Error`, so that "toner low" does not make
/// a working printer look broken. `Report` never counts.
fn fault_bit(kind: ReasonKind, severity: Severity, s: Switches) -> u32 {
    use printer::*;
    let own = match kind {
        ReasonKind::MediaEmpty => NO_MEDIA,
        ReasonKind::MediaEnd => MEDIA_END,
        ReasonKind::MediaJam => FEED_ERROR,
        ReasonKind::MediaMismatch => MEDIA_MISMATCH,
        ReasonKind::CoverOpen => COVER_OPEN,
        ReasonKind::CutterFault => CUTTER_JAM,
        ReasonKind::Overheated | ReasonKind::Cooling => OVERHEAT,
        ReasonKind::BufferFull => BUFFER_FULL,
        ReasonKind::PoweredOff => POWER_OFF,
        ReasonKind::CommunicationError => TRANSMISSION_ERROR,
        ReasonKind::HardwareFault => HARDWARE_FAULT,
        ReasonKind::Busy => BUSY,
        ReasonKind::MediaLow
        | ReasonKind::MarkerEmpty
        | ReasonKind::MarkerLow
        | ReasonKind::Paused
        | ReasonKind::Other => 0,
    };
    match (own, severity) {
        (_, Severity::Report) => 0,
        (0, Severity::Error) if !s.drop_unmapped => OTHER_FAULT,
        _ => own,
    }
}

/// The printer word for what was observed.
pub fn printer_word(observed: &Observed<'_>) -> u32 {
    word_with(observed, Switches::SOUND)
}

pub(crate) fn word_with(o: &Observed<'_>, s: Switches) -> u32 {
    use printer::*;
    let mut word = 0;
    let mut set = |on: bool, bit: u32| word |= if on { bit } else { 0 };
    set(o.connected, CONNECTED);
    set(o.unknown_model, UNKNOWN_MODEL);
    set(o.wrong_mode, WRONG_MODE);
    set(o.job_at_printer, PRINTING);
    // Never read is as stale as too old.
    set(o.stale || o.status.is_none(), STALE);
    let mut idle = false;
    if let Some(status) = o.status {
        set(status.state == DeviceState::Processing, PRINTING);
        for r in status.reasons.as_slice() {
            word |= fault_bit(r.kind, r.severity, s);
        }
        if status.reasons.overflowed() {
            word |= OTHER_FAULT;
        }
        idle = status.is_ready();
    }
    let mut blockers = FAULTS | PRINTING | STALE;
    if s.ready_when_stale {
        blockers &= !STALE;
    }
    if idle && word & CONNECTED != 0 && word & blockers == 0 {
        word |= READY;
    }
    word
}

/// Whole units of 10 seconds since the status was read; 255 means "2,550 s or
/// more, or never".
pub fn age_units(seconds: Option<u64>) -> u8 {
    seconds.map_or(u8::MAX, |s| u8::try_from(s / 10).unwrap_or(u8::MAX))
}

/// One printer in a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Which printer; the sync says which device a slot is.
    pub slot: u8,
    /// Its word.
    pub word: u32,
    /// See [`age_units`].
    pub age: u8,
}

/// Why a frame was refused, or could not be made. Nothing is read from a
/// refused frame: every status in it is unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// A version this build does not know.
    Version,
    /// More than [`MAX_PRINTERS`] printers.
    TooManyPrinters,
    /// The length is not `6 + 6·N`.
    Length,
    /// A slot appears twice.
    DuplicateSlot,
}

/// A whole or delta status frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    delta: bool,
    system: u32,
    printers: Vec<Entry>,
}

impl Frame {
    /// A full frame. Reserved bits are cleared.
    pub fn full(system: u32, printers: &[Entry]) -> Result<Frame, FrameError> {
        check_slots(printers)?;
        Ok(Frame {
            delta: false,
            system: system & system::KNOWN,
            printers: printers
                .iter()
                .map(|e| Entry {
                    word: e.word & printer::KNOWN,
                    ..*e
                })
                .collect(),
        })
    }

    /// Is this a delta?
    pub fn is_delta(&self) -> bool {
        self.delta
    }

    /// The system word.
    pub fn system(&self) -> u32 {
        self.system
    }

    /// The printers listed.
    pub fn printers(&self) -> &[Entry] {
        &self.printers
    }

    /// The bytes on the wire.
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.push(VERSION | if self.delta { DELTA } else { 0 });
        out.extend_from_slice(&self.system.to_le_bytes());
        out.push(self.printers.len() as u8);
        for e in &self.printers {
            out.push(e.slot);
            out.extend_from_slice(&e.word.to_le_bytes());
            out.push(e.age);
        }
    }

    /// Reads one frame. Reserved bits are ignored.
    pub fn decode(bytes: &[u8]) -> Result<Frame, FrameError> {
        Self::decode_with(bytes, Switches::SOUND)
    }

    pub(crate) fn decode_with(bytes: &[u8], s: Switches) -> Result<Frame, FrameError> {
        let Some(&format) = bytes.first() else {
            return Err(FrameError::Length);
        };
        if format & !DELTA != VERSION {
            return Err(FrameError::Version);
        }
        let [_, a, b, c, d, count, rest @ ..] = bytes else {
            return Err(FrameError::Length);
        };
        let count = usize::from(*count);
        if count > MAX_PRINTERS {
            return Err(FrameError::TooManyPrinters);
        }
        if rest.len() != 6 * count {
            return Err(FrameError::Length);
        }
        let mask = |word: u32, known: u32| {
            if s.decode_keeps_reserved {
                word
            } else {
                word & known
            }
        };
        // The length check above means nothing is left over.
        let printers: Vec<Entry> = rest
            .as_chunks::<6>()
            .0
            .iter()
            .map(|p| Entry {
                slot: p[0],
                word: mask(u32::from_le_bytes([p[1], p[2], p[3], p[4]]), printer::KNOWN),
                age: p[5],
            })
            .collect();
        check_slots(&printers)?;
        Ok(Frame {
            delta: format & DELTA != 0,
            system: mask(u32::from_le_bytes([*a, *b, *c, *d]), system::KNOWN),
            printers,
        })
    }

    /// What to send after `previous` (both full frames): nothing if no word
    /// changed, a full frame if the set of slots changed, otherwise a delta
    /// listing only the printers whose word differs. An age alone is no change.
    pub fn changes_since(&self, previous: &Frame) -> Option<Frame> {
        self.changes_with(previous, Switches::SOUND)
    }

    pub(crate) fn changes_with(&self, previous: &Frame, s: Switches) -> Option<Frame> {
        let find = |slot: u8| previous.printers.iter().find(|e| e.slot == slot);
        if self.printers.len() != previous.printers.len()
            || self.printers.iter().any(|e| find(e.slot).is_none())
        {
            return Some(self.clone());
        }
        let printers: Vec<Entry> = self
            .printers
            .iter()
            .filter(|e| {
                find(e.slot).is_some_and(|p| p.word != e.word || (s.delta_by_age && p.age != e.age))
            })
            .copied()
            .collect();
        if printers.is_empty() && self.system == previous.system {
            return None;
        }
        Some(Frame {
            delta: true,
            system: self.system,
            printers,
        })
    }

    /// Updates this picture with a later frame. A full frame replaces it; a
    /// delta overwrites the system word and the printers it lists. A listed
    /// slot this picture does not know is ignored (its status stays unknown).
    ///
    /// Ordering and replay are the sealed channel's job (DIO08).
    pub fn apply(&mut self, later: &Frame) {
        self.apply_with(later, Switches::SOUND);
    }

    pub(crate) fn apply_with(&mut self, later: &Frame, s: Switches) {
        if !later.delta {
            self.clone_from(later);
            return;
        }
        if !s.apply_drops_system {
            self.system = later.system;
        }
        for update in &later.printers {
            if let Some(held) = self.printers.iter_mut().find(|e| e.slot == update.slot) {
                *held = *update;
            }
        }
    }
}

fn check_slots(printers: &[Entry]) -> Result<(), FrameError> {
    if printers.len() > MAX_PRINTERS {
        return Err(FrameError::TooManyPrinters);
    }
    let mut seen = [false; 256];
    for e in printers {
        if core::mem::replace(&mut seen[usize::from(e.slot)], true) {
            return Err(FrameError::DuplicateSlot);
        }
    }
    Ok(())
}
