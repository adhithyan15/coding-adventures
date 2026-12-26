//! A flash that misbehaves on demand (feature `fake`).
//!
//! It models what RAD02 6.2 and 6.4.1 allow a chip to do:
//!
//! * programming happens in units. A run of several units (a record body) may
//!   only go onto reliably erased cells; a single unit (a mark) may also go
//!   onto an unstable cell that **last read erased**, which is the exception
//!   F2 allows. Anything else is recorded as a **misuse**;
//! * until `sync`, a program or erase may be cut, which leaves **torn** units
//!   or a **ghost** block whose every read may differ;
//! * a torn or ghost unit reads as its stored bytes, erased or garbage, as the
//!   test's *reading plan* says, and may differ between two reads (a
//!   flickering mark or a marginal cell);
//! * any call can fail, lie or lose the device.
//!
//! It also collects the image after every mutating call, which is exactly the
//! set of states a power cut could leave.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec;
use alloc::vec::Vec;

use mono_clock::{Ticks, Wait};

use crate::flash::{FlashError, FlashGeometry, FlashRegion};

/// What one read of an unstable unit shows.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum View {
    /// The bytes last written (before an interrupted erase: what was there).
    Stored,
    /// Erased.
    Erased,
    /// Neither: not a record, not erased, not a set mark.
    Garbage,
}

/// How successive reads of unstable cells come out. Reads alternate between
/// the two entries, so `[Stored, Garbage]` is a cell that flickers.
#[derive(Clone, Default, Debug)]
pub struct Plan {
    /// By `(block, program unit)`.
    pub units: BTreeMap<(u16, u32), [View; 2]>,
    /// Blank-check answers for a ghost or torn block.
    pub blank: BTreeMap<u16, [bool; 2]>,
}

/// One block's cells.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Block {
    /// Stored bytes.
    pub data: Vec<u8>,
    /// Program units whose reads may differ: left by a program or erase that
    /// was never synced.
    pub torn: Vec<bool>,
    /// An erase that was never synced: `data` is what was there before.
    pub ghost: bool,
}

impl Block {
    /// Whether any cell of the block may read differently from its data.
    pub fn unstable(&self) -> bool {
        self.ghost || self.torn.iter().any(|&t| t)
    }
}

/// What a scripted fault does to one call.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fault {
    /// The call returns this error; a program or erase is left interrupted.
    /// `Disconnected` also fails every later call.
    Fail(FlashError),
    /// A program or erase returns `Ok` and changes nothing. No effect on
    /// other calls.
    Ignored,
}

/// Work not yet made durable.
#[derive(Clone, Copy)]
enum Pending {
    Program { block: u16, unit: u32, units: u32 },
    Erase(u16),
}

/// The fake region.
#[derive(Clone)]
pub struct FakeFlash {
    geometry: FlashGeometry,
    /// The cells.
    pub blocks: Vec<Block>,
    /// How unstable cells read.
    pub plan: Plan,
    /// Blocks whose every read and blank check fails.
    pub unreadable: BTreeSet<u16>,
    /// `(call, block)`: the block becomes unreadable from that call on.
    pub unreadable_from: Option<(u32, u16)>,
    /// Blocks that will not erase.
    pub stuck: BTreeSet<u16>,
    /// Faults by call number (the first call is 0).
    pub faults: BTreeMap<u32, Fault>,
    /// The fake's time: a wait whose deadline is not after it times out.
    pub now: Ticks,
    /// Calls made so far.
    pub calls: u32,
    /// Programs made so far.
    pub programs: u32,
    /// Erases made so far.
    pub erases: u32,
    /// Programs onto cells that were not reliably erased. Must stay 0.
    pub misuse: u32,
    /// The image after each mutating call, when `Some`.
    pub cuts: Option<Vec<Vec<Block>>>,
    dead: bool,
    pending: Vec<Pending>,
    reads: BTreeMap<(u16, u32), u32>,
    last: BTreeMap<(u16, u32), View>,
    blanks: BTreeMap<u16, u32>,
}

/// A byte that is never the erased value or a mark byte.
const GARBAGE: u8 = 0x33;

impl FakeFlash {
    /// A blank region.
    pub fn new(geometry: FlashGeometry) -> Self {
        let block = Block {
            data: vec![geometry.erased; geometry.block_bytes as usize],
            torn: vec![false; (geometry.block_bytes / u32::from(geometry.program_bytes)) as usize],
            ghost: false,
        };
        FakeFlash {
            geometry,
            blocks: vec![block; usize::from(geometry.blocks)],
            plan: Plan::default(),
            unreadable: BTreeSet::new(),
            unreadable_from: None,
            stuck: BTreeSet::new(),
            faults: BTreeMap::new(),
            now: Ticks(0),
            calls: 0,
            programs: 0,
            erases: 0,
            misuse: 0,
            cuts: None,
            dead: false,
            pending: Vec::new(),
            reads: BTreeMap::new(),
            last: BTreeMap::new(),
            blanks: BTreeMap::new(),
        }
    }

    /// `blocks` blocks of 256 bytes, programmed 4 bytes at a time.
    pub fn small(blocks: u16) -> Self {
        Self::new(FlashGeometry {
            blocks,
            block_bytes: 256,
            program_bytes: 4,
            programs_per_unit: 1,
            erased: 0xFF,
            endurance: 10_000,
        })
    }

    /// Forgets the run so far, keeping the cells: a power cycle.
    pub fn restart(&mut self) {
        self.dead = false;
        self.faults.clear();
        self.calls = 0;
        self.pending.clear();
        self.reads.clear();
        self.last.clear();
        self.blanks.clear();
        if let Some(cuts) = &mut self.cuts {
            cuts.clear();
        }
    }

    fn snapshot(&mut self) {
        if let Some(cuts) = &mut self.cuts {
            cuts.push(self.blocks.clone());
        }
    }

    /// The checks every call makes first; returns a lie to tell, if scripted.
    fn enter(&mut self, wait: Wait) -> Result<bool, FlashError> {
        if let Some((from, block)) = self.unreadable_from {
            if self.calls >= from {
                self.unreadable.insert(block);
            }
        }
        if let Wait::Until(deadline) = wait {
            if self.now >= deadline {
                return Err(FlashError::Timeout);
            }
        }
        let call = self.calls;
        self.calls += 1;
        if self.dead {
            return Err(FlashError::Disconnected);
        }
        match self.faults.get(&call) {
            Some(Fault::Ignored) => Ok(true),
            Some(&Fault::Fail(error)) => {
                self.dead |= error == FlashError::Disconnected;
                Err(error)
            }
            None => Ok(false),
        }
    }

    /// Splits a range into `(block, offset in block, length)`, or refuses it.
    fn range(&self, offset: u32, len: usize) -> Result<Vec<(u16, u32, u32)>, FlashError> {
        let size = u64::from(self.geometry.block_bytes);
        let end = u64::from(offset) + len as u64;
        if end > size * u64::from(self.geometry.blocks) {
            return Err(FlashError::OutOfRange);
        }
        let mut out = Vec::new();
        let mut at = u64::from(offset);
        while at < end {
            let within = at % size;
            let take = (size - within).min(end - at);
            out.push(((at / size) as u16, within as u32, take as u32));
            at += take;
        }
        Ok(out)
    }

    /// The byte a read shows for byte `k` of a unit seen as `view`.
    fn shown(&self, block: u16, byte: usize, view: View) -> u8 {
        match view {
            View::Stored => self.blocks[usize::from(block)].data[byte],
            View::Erased => self.geometry.erased,
            View::Garbage => GARBAGE,
        }
    }
}

impl FlashRegion for FakeFlash {
    fn geometry(&self) -> FlashGeometry {
        self.geometry
    }

    fn read(&mut self, offset: u32, buf: &mut [u8], wait: Wait) -> Result<(), FlashError> {
        self.enter(wait)?;
        let program = u32::from(self.geometry.program_bytes);
        let mut out = 0;
        for (block, start, len) in self.range(offset, buf.len())? {
            if self.unreadable.contains(&block) {
                return Err(FlashError::ReadFailed);
            }
            let mut view = View::Stored;
            let mut unit = u32::MAX;
            for byte in start..start + len {
                if byte / program != unit {
                    unit = byte / program;
                    let cells = &self.blocks[usize::from(block)];
                    view = View::Stored;
                    if cells.torn[unit as usize] {
                        if let Some(plan) = self.plan.units.get(&(block, unit)) {
                            let n = self.reads.entry((block, unit)).or_insert(0);
                            view = plan[(*n % 2) as usize];
                            *n += 1;
                        }
                        self.last.insert((block, unit), view);
                    }
                }
                buf[out] = self.shown(block, byte as usize, view);
                out += 1;
            }
        }
        Ok(())
    }

    fn blank_check(&mut self, offset: u32, len: u32, wait: Wait) -> Result<bool, FlashError> {
        self.enter(wait)?;
        let mut blank = true;
        for (block, start, len) in self.range(offset, len as usize)? {
            if self.unreadable.contains(&block) {
                return Err(FlashError::ReadFailed);
            }
            let cells = &self.blocks[usize::from(block)];
            let range = start as usize..(start + len) as usize;
            let stored = cells.data[range].iter().all(|&b| b == self.geometry.erased);
            blank &= match self.plan.blank.get(&block).filter(|_| cells.unstable()) {
                Some(plan) => {
                    let n = self.blanks.entry(block).or_insert(0);
                    let answer = plan[(*n % 2) as usize];
                    *n += 1;
                    answer
                }
                None => stored,
            };
        }
        Ok(blank)
    }

    fn program(&mut self, offset: u32, data: &[u8], wait: Wait) -> Result<(), FlashError> {
        let fault = self.enter(wait);
        let program = u32::from(self.geometry.program_bytes);
        if !offset.is_multiple_of(program) || !data.len().is_multiple_of(program as usize) {
            return Err(FlashError::Unaligned);
        }
        let parts = self.range(offset, data.len())?;
        // A failing program is left half done, so it changes cells too.
        let failed = match fault {
            Err(error @ (FlashError::Disconnected | FlashError::Timeout)) if self.dead => {
                return Err(error)
            }
            Ok(true) => return Ok(()),
            other => other.err(),
        };
        self.programs += 1;
        let mut from = 0;
        for (block, start, len) in parts {
            let erased = self.geometry.erased;
            let cells = &mut self.blocks[usize::from(block)];
            let range = start as usize..(start + len) as usize;
            let units = (start / program) as usize..((start + len) / program) as usize;
            // One unit that just read erased may be programmed (F2).
            let exception = units.len() == 1
                && cells.torn[units.start]
                && match self.last.get(&(block, units.start as u32)) {
                    Some(View::Erased) => true,
                    Some(View::Stored) => cells.data[range.clone()].iter().all(|&b| b == erased),
                    _ => false,
                };
            if !exception
                && (cells.data[range.clone()].iter().any(|&b| b != erased)
                    || cells.torn[units.clone()].iter().any(|&t| t))
            {
                self.misuse += 1;
                return Err(FlashError::NotErased);
            }
            cells.data[range].copy_from_slice(&data[from..from + len as usize]);
            cells.torn[units].fill(true);
            from += len as usize;
            self.pending.push(Pending::Program {
                block,
                unit: start / program,
                units: len / program,
            });
        }
        self.snapshot();
        match failed {
            Some(error) => {
                self.pending.clear();
                Err(error)
            }
            None => Ok(()),
        }
    }

    fn erase(&mut self, block: u16, wait: Wait) -> Result<(), FlashError> {
        let fault = self.enter(wait);
        if block >= self.geometry.blocks {
            return Err(FlashError::OutOfRange);
        }
        let failed = match fault {
            Err(error) if self.dead => return Err(error),
            // A lying erase of unstable cells would break F1.
            Ok(true) if !self.blocks[usize::from(block)].unstable() => return Ok(()),
            other => other.err(),
        };
        self.erases += 1;
        let cells = &mut self.blocks[usize::from(block)];
        cells.ghost = true;
        cells.torn.fill(true);
        self.snapshot();
        if let Some(error) = failed {
            return Err(error);
        }
        if self.stuck.contains(&block) {
            return Err(FlashError::Hardware);
        }
        self.pending.push(Pending::Erase(block));
        Ok(())
    }

    fn sync(&mut self, wait: Wait) -> Result<(), FlashError> {
        // `Ignored` does not apply: a sync that lies would break F1 and F3.
        match self.enter(wait) {
            Ok(_) => {}
            Err(error) => {
                self.pending.clear();
                return Err(error);
            }
        }
        for work in core::mem::take(&mut self.pending) {
            match work {
                Pending::Program { block, unit, units } => {
                    let torn = &mut self.blocks[usize::from(block)].torn;
                    torn[unit as usize..(unit + units) as usize].fill(false);
                }
                Pending::Erase(block) => {
                    let cells = &mut self.blocks[usize::from(block)];
                    cells.data.fill(self.geometry.erased);
                    cells.torn.fill(false);
                    cells.ghost = false;
                }
            }
        }
        self.snapshot();
        Ok(())
    }
}
