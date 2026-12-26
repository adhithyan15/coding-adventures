//! In-memory media: a well-behaved one and one that fails on demand.

use alloc::vec;
use alloc::vec::Vec;

use fault_plan::FaultPlan;

use crate::medium::{Geometry, LogMedium};

/// Why a fake medium refused.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediumError {
    /// The (simulated) machine has lost power.
    Crashed,
    /// Outside the segment.
    OutOfBounds,
    /// Not a multiple of the write unit.
    Misaligned,
    /// Writing over bytes that were not erased.
    NotErased,
    /// Injected read failure.
    ReadFailed,
    /// Injected sync failure.
    SyncFailed,
    /// Injected "device full".
    Full,
}

/// A medium held in memory.
#[derive(Clone)]
pub struct MemoryMedium {
    geometry: Geometry,
    segments: Vec<Vec<u8>>,
}

impl MemoryMedium {
    /// An erased medium of this shape.
    pub fn new(geometry: Geometry) -> Self {
        let segment = vec![geometry.erased; geometry.segment_bytes as usize];
        MemoryMedium {
            geometry,
            segments: vec![segment; usize::from(geometry.segments)],
        }
    }

    /// The raw bytes of a segment (empty if there is no such segment).
    pub fn segment(&self, seg: u16) -> &[u8] {
        self.segments
            .get(usize::from(seg))
            .map_or(&[], Vec::as_slice)
    }

    /// Stores bytes with no checks at all: damage, or a hand-made image.
    /// Bytes that fall outside the segment are ignored.
    pub fn overwrite(&mut self, seg: u16, offset: u32, data: &[u8]) {
        if let Some(bytes) = self.segments.get_mut(usize::from(seg)) {
            for (slot, &byte) in bytes.iter_mut().skip(offset as usize).zip(data) {
                *slot = byte;
            }
        }
    }

    /// Flips one bit, if it exists.
    pub fn flip_bit(&mut self, seg: u16, offset: u32, bit: u8) {
        if let Some(&byte) = self.segment(seg).get(offset as usize) {
            self.overwrite(seg, offset, &[byte ^ (1 << (bit % 8))]);
        }
    }

    fn range(&self, seg: u16, offset: u32, len: usize) -> Result<usize, MediumError> {
        let end = (offset as usize).checked_add(len);
        match end {
            Some(end) if seg < self.geometry.segments && end <= self.segment(seg).len() => {
                Ok(offset as usize)
            }
            _ => Err(MediumError::OutOfBounds),
        }
    }

    fn check_append(&self, seg: u16, offset: u32, data: &[u8]) -> Result<(), MediumError> {
        let start = self.range(seg, offset, data.len())?;
        let unit = usize::from(self.geometry.write_unit).max(1);
        if !start.is_multiple_of(unit) || !data.len().is_multiple_of(unit) {
            return Err(MediumError::Misaligned);
        }
        let target = &self.segment(seg)[start..start + data.len()];
        if target.iter().any(|&b| b != self.geometry.erased) {
            return Err(MediumError::NotErased);
        }
        Ok(())
    }
}

impl LogMedium for MemoryMedium {
    type Error = MediumError;

    fn geometry(&self) -> Geometry {
        self.geometry
    }

    fn read(&mut self, seg: u16, offset: u32, buf: &mut [u8]) -> Result<(), MediumError> {
        let start = self.range(seg, offset, buf.len())?;
        buf.copy_from_slice(&self.segment(seg)[start..start + buf.len()]);
        Ok(())
    }

    fn append(&mut self, seg: u16, offset: u32, data: &[u8]) -> Result<(), MediumError> {
        self.check_append(seg, offset, data)?;
        self.overwrite(seg, offset, data);
        Ok(())
    }

    fn sync(&mut self, _seg: u16) -> Result<(), MediumError> {
        Ok(())
    }

    fn erase(&mut self, seg: u16) -> Result<(), MediumError> {
        let erased = self.geometry.erased;
        let bytes = self
            .segments
            .get_mut(usize::from(seg))
            .ok_or(MediumError::OutOfBounds)?;
        bytes.fill(erased);
        Ok(())
    }
}

/// The operations a fault can be attached to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediumOp {
    /// `read`
    Read,
    /// `append`
    Append,
    /// `sync`
    Sync,
    /// `erase`
    Erase,
}

/// What can go wrong.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediumEffect {
    /// Power is lost before the operation; every later call fails.
    CrashBefore,
    /// The operation happens, then power is lost.
    CrashAfter,
    /// Only the first `keep` bytes of an append are stored, then a crash.
    TornAppend {
        /// Bytes that reach the medium.
        keep: u32,
    },
    /// A crash that drops everything appended since the last sync.
    LoseUnsynced,
    /// Flips a stored bit in the segment being operated on, then carries on.
    FlipBit {
        /// Byte offset in the segment.
        offset: u32,
        /// Bit number, taken modulo 8.
        bit: u8,
    },
    /// The read fails.
    ReadError,
    /// The sync fails; what reached the medium is unknown.
    SyncError,
    /// The append is refused for lack of space.
    Full,
}

/// A medium that fails as its [`FaultPlan`] says, and that keeps track of which
/// bytes have been synced.
pub struct FaultyMedium {
    /// What reads see.
    current: MemoryMedium,
    /// What is certain to survive a power cut.
    durable: MemoryMedium,
    /// Appends not yet synced.
    unsynced: Vec<(u16, u32, Vec<u8>)>,
    faults: FaultPlan<MediumOp, MediumEffect>,
    dead: bool,
}

impl FaultyMedium {
    /// Wraps `medium`, whose present content counts as durable.
    pub fn new(medium: MemoryMedium, faults: FaultPlan<MediumOp, MediumEffect>) -> Self {
        FaultyMedium {
            current: medium.clone(),
            durable: medium,
            unsynced: Vec::new(),
            faults,
            dead: false,
        }
    }

    /// The plan, for its counters and trace.
    pub fn faults(&self) -> &FaultPlan<MediumOp, MediumEffect> {
        &self.faults
    }

    /// The process dies but the machine does not: the next process sees every
    /// appended byte, yet what was not synced is still only in a cache and a
    /// later power cut can lose it. `faults` is the new process's plan.
    pub fn restart(self, faults: FaultPlan<MediumOp, MediumEffect>) -> FaultyMedium {
        FaultyMedium {
            faults,
            dead: false,
            ..self
        }
    }

    /// Restart after a crash in which every unsynced append reached the medium.
    /// (A power cut that loses them is [`MediumEffect::LoseUnsynced`].)
    pub fn reboot(self) -> MemoryMedium {
        self.reboot_keeping(&mut |_| true)
    }

    /// Restart after a power cut in which each unsynced write unit reached the
    /// medium only if `keep` says so, in any combination.
    pub fn reboot_keeping(self, keep: &mut dyn FnMut(usize) -> bool) -> MemoryMedium {
        let mut medium = self.durable;
        let unit = usize::from(medium.geometry.write_unit).max(1);
        let mut number = 0;
        for (seg, offset, data) in &self.unsynced {
            for (i, piece) in data.chunks(unit).enumerate() {
                if keep(number) {
                    medium.overwrite(*seg, offset + (i * unit) as u32, piece);
                }
                number += 1;
            }
        }
        medium
    }

    /// Consults the plan; applies the effects common to every operation.
    fn begin(&mut self, op: MediumOp, seg: u16) -> Result<Option<MediumEffect>, MediumError> {
        if self.dead {
            return Err(MediumError::Crashed);
        }
        match self.faults.next(op) {
            Some(MediumEffect::CrashBefore) => self.die(),
            Some(MediumEffect::LoseUnsynced) => {
                self.current = self.durable.clone();
                self.unsynced.clear();
                self.die()
            }
            Some(MediumEffect::FlipBit { offset, bit }) => {
                self.current.flip_bit(seg, offset, bit);
                self.durable.flip_bit(seg, offset, bit);
                Ok(None)
            }
            other => Ok(other),
        }
    }

    fn die<T>(&mut self) -> Result<T, MediumError> {
        self.dead = true;
        Err(MediumError::Crashed)
    }

    /// Returns the result, unless the plan says power went just afterwards.
    fn finish(&mut self, effect: Option<MediumEffect>) -> Result<(), MediumError> {
        match effect {
            Some(MediumEffect::CrashAfter) => self.die(),
            _ => Ok(()),
        }
    }
}

impl LogMedium for FaultyMedium {
    type Error = MediumError;

    fn geometry(&self) -> Geometry {
        self.current.geometry
    }

    fn read(&mut self, seg: u16, offset: u32, buf: &mut [u8]) -> Result<(), MediumError> {
        let effect = self.begin(MediumOp::Read, seg)?;
        if effect == Some(MediumEffect::ReadError) {
            return Err(MediumError::ReadFailed);
        }
        self.current.read(seg, offset, buf)?;
        self.finish(effect)
    }

    fn append(&mut self, seg: u16, offset: u32, data: &[u8]) -> Result<(), MediumError> {
        let effect = self.begin(MediumOp::Append, seg)?;
        match effect {
            Some(MediumEffect::Full) => return Err(MediumError::Full),
            Some(MediumEffect::TornAppend { keep }) => {
                self.current.check_append(seg, offset, data)?;
                let part = &data[..data.len().min(keep as usize)];
                // Like any unsynced write, the part is in the cache: a
                // restart sees it, a power cut may keep or lose it.
                self.current.overwrite(seg, offset, part);
                self.unsynced.push((seg, offset, part.to_vec()));
                return self.die();
            }
            _ => {}
        }
        self.current.append(seg, offset, data)?;
        self.unsynced.push((seg, offset, data.to_vec()));
        self.finish(effect)
    }

    fn sync(&mut self, seg: u16) -> Result<(), MediumError> {
        let effect = self.begin(MediumOp::Sync, seg)?;
        if effect == Some(MediumEffect::SyncError) {
            return Err(MediumError::SyncFailed);
        }
        let durable = &mut self.durable;
        self.unsynced.retain(|(s, offset, data)| {
            if *s == seg {
                durable.overwrite(*s, *offset, data);
            }
            *s != seg
        });
        self.finish(effect)
    }

    fn erase(&mut self, seg: u16) -> Result<(), MediumError> {
        let effect = self.begin(MediumOp::Erase, seg)?;
        self.current.erase(seg)?;
        self.durable.erase(seg)?;
        self.unsynced.retain(|(s, _, _)| *s != seg);
        self.finish(effect)
    }
}
