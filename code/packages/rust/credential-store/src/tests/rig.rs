//! A small bench for the targeted tests: a fake region that keeps its cells
//! across "power cycles", and stores opened on it.

use std::vec;
use std::vec::Vec;

use mono_clock::Wait;

use super::explorer::{Search, Shape};
use crate::fake::{Block, FakeFlash, Fault};
use crate::flash::FlashError;
use crate::store::{Opened, RotatingStore, Written};

pub const W: Wait = Wait::NoWait;
pub const SEALED: Written = Written::Committed { sealed: true };
pub const UNSEALED: Written = Written::Committed { sealed: false };

pub type Store<'a> = RotatingStore<'a, &'a mut FakeFlash>;

/// What an open said, owned.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Seen {
    Current {
        record: Vec<u8>,
        recovered: bool,
        sealed: bool,
    },
    Unformatted,
    Corrupt,
    Unknown,
}

/// The common clean answer.
pub fn current(record: &[u8]) -> Seen {
    Seen::Current {
        record: record.to_vec(),
        recovered: false,
        sealed: true,
    }
}

/// The answer after a scrub.
pub fn recovered(record: &[u8]) -> Seen {
    Seen::Current {
        record: record.to_vec(),
        recovered: true,
        sealed: true,
    }
}

pub fn seen(opened: Opened<'_>) -> Seen {
    match opened {
        Opened::Current { record, report } => Seen::Current {
            record: record.to_vec(),
            recovered: report.recovered,
            sealed: report.sealed,
        },
        Opened::Unformatted => Seen::Unformatted,
        Opened::Corrupt => Seen::Corrupt,
        Opened::Unknown => Seen::Unknown,
    }
}

pub struct Rig {
    pub shape: Shape,
    pub flash: FakeFlash,
    work: Vec<u8>,
}

impl Rig {
    /// A blank region.
    pub fn blank(shape: Shape) -> Self {
        let mut flash = FakeFlash::new(shape.geometry());
        flash.cuts = Some(Vec::new());
        Rig {
            shape,
            flash,
            work: vec![0; 1024],
        }
    }

    /// A formatted store holding `[1]` (and, with a fallback, the empty
    /// record before it).
    pub fn new(shape: Shape) -> Self {
        let mut rig = Self::blank(shape);
        rig.flash.blocks = Search::initial(shape);
        rig
    }

    /// Power-cycles the fake, keeping cells and persistent faults.
    pub fn cycle(&mut self) {
        self.flash.restart();
        self.flash.plan = Default::default();
    }

    /// Runs `body` with a fresh handle, after a power cycle unless faults are
    /// already scripted.
    pub fn with<T>(&mut self, body: impl FnOnce(&mut Store<'_>) -> T) -> T {
        let mut store = self.shape.open_store(&mut self.flash, &mut self.work);
        body(&mut store)
    }

    pub fn open(&mut self) -> Seen {
        self.cycle();
        self.with(|s| seen(s.open(W)))
    }

    /// Open then write, on one handle.
    pub fn write(&mut self, payload: &[u8]) -> Result<Written, crate::store::WriteError> {
        self.cycle();
        self.with(|s| {
            s.open(W);
            s.write(payload, W)
        })
    }

    /// Flips bytes of slot `i` at `at`: a media fault.
    pub fn damage(&mut self, i: u8, at: u32) {
        self.flash.blocks[usize::from(i)].data[at as usize] ^= 0xA5;
    }

    /// The slot holding the newest complete record.
    pub fn top_slot(&self) -> u8 {
        (0..self.shape.n)
            .filter_map(|i| {
                self.shape
                    .complete(&self.flash.blocks[usize::from(i)], i)
                    .map(|(g, _)| (g, i))
            })
            .max()
            .map(|(_, i)| i)
            .expect("a record")
    }

    /// How many complete records are at rest.
    pub fn records(&self) -> usize {
        (0..self.shape.n)
            .filter(|&i| {
                self.shape
                    .complete(&self.flash.blocks[usize::from(i)], i)
                    .is_some()
            })
            .count()
    }

    /// Call numbers of the calls a run of `body` makes, after the open.
    pub fn calls_of(&mut self, body: impl FnOnce(&mut Store<'_>)) -> (u32, u32, Vec<Vec<Block>>) {
        let image = self.flash.blocks.clone();
        self.cycle();
        let (from, to) = self.with(|s| {
            s.open(W);
            let from = s.io(|f| {
                f.cuts = Some(Vec::new());
                f.calls
            });
            body(s);
            (from, s.io(|f| f.calls))
        });
        let cuts = self.flash.cuts.take().unwrap_or_default();
        self.flash.cuts = Some(Vec::new());
        self.flash.blocks = image;
        (from, to, cuts)
    }

    /// Scripts `fault` at call `at` of the next run (after a power cycle).
    pub fn fault(&mut self, at: u32, fault: Fault) {
        self.flash.faults.insert(at, fault);
    }

    /// The first call at or after `from` for which the fake, given `fault`,
    /// makes the write report something other than a sealed commit, matching
    /// `want`; panics if no call does (a scripted fault must fire).
    pub fn find_fault<T: PartialEq + std::fmt::Debug>(
        &mut self,
        fault: Fault,
        payload: &[u8],
        want: impl Fn(&Result<Written, crate::store::WriteError>, &Rig) -> Option<T>,
    ) -> (u32, T) {
        let image = self.flash.blocks.clone();
        let (from, to, _) = self.calls_of(|s| {
            let _ = s.write(payload, W);
        });
        for at in from..to {
            self.flash.blocks = image.clone();
            self.cycle();
            self.fault(at, fault);
            let result = self.with(|s| {
                s.open(W);
                s.write(payload, W)
            });
            if let Some(found) = want(&result, self) {
                return (at, found);
            }
        }
        panic!("no call produced the wanted outcome under {fault:?}");
    }
}

pub const HARD: Fault = Fault::Fail(FlashError::Hardware);
