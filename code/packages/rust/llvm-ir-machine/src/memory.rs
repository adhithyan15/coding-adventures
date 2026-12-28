//! Memory with provenance (LANG110 SM29).
//!
//! ```text
//!   0x0000  null page: every access is NullAccess
//!   0x10000000 ┌──────────┐ gap ┌──────┐ gap ┌──────── … addresses only go up
//!              │ @global  │ 16+ │alloca│ 16+ │ heap
//!              └──────────┘     └──────┘     └────────
//! ```
//!
//! An object sits at **exactly** its alignment: a multiple of it and not of
//! twice it, so a `[N x i8]` starts at an odd address and an `i64` access to
//! it is caught as misaligned rather than working by luck of placement.
//!
//! Every object is one *allocation* with its own bytes and one mark per byte:
//! written, never written, or poison. An address is never handed out twice, so
//! a pointer into a returned-from frame is caught for ever.
//!
//! A [`Pointer`] carries the base of the allocation it was derived from, so
//! walking off one object into the next is out of bounds even though the
//! address is mapped. A pointer made from an integer has no provenance and is
//! resolved by address when used, which is weaker than LLVM (§4).
//!
//! Provenance survives a trip through memory: a `store ptr` notes the base
//! beside the eight bytes, a `load ptr` of the same place reads it back, and
//! any other write over those bytes forgets it.

use std::collections::BTreeMap;

use crate::error::{Poison, UbKind};

/// The first address handed out.
const FIRST: u64 = 0x1000_0000;
/// Charged for every allocation ever made, live or dead: its record stays.
const RECORD: u64 = 96;
/// Charged for each remembered pointer provenance.
const PROVENANCE: u64 = 48;
/// The gap after an object, so one past its end is nobody else's start.
const GAP: u64 = 16;
/// Addresses below this are the null page.
const NULL_PAGE: u64 = 0x1000;

const WRITTEN: u8 = 0;
const POISONED: [Poison; 4] = [Poison::Uninitialised, Poison::ShiftAmount, Poison::FpToInt, Poison::InboundsGep];

fn mark_of(p: Poison) -> u8 {
    1 + POISONED.iter().position(|q| *q == p).unwrap_or(0) as u8
}

/// An address, and the base of the object it came from (0: none).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pointer {
    pub addr: u64,
    pub base: u64,
}

#[derive(Debug)]
struct Alloc {
    data: Vec<u8>,
    mark: Vec<u8>,
    len: u64,
    live: bool,
    constant: bool,
    /// Offset of a stored pointer to the base it was derived from.
    pointers: BTreeMap<u64, u64>,
}

/// Why an allocation was refused. The difference matters to one caller: only a
/// heap request that the ceiling refused is a full heap (SM30).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutOfMemory {
    /// The memory ceiling has no room for the charge.
    OverBudget,
    /// The size or address cannot be represented, or the host has no bytes:
    /// no ceiling, however large, would have helped.
    Unavailable,
}

#[derive(Debug)]
pub struct Memory {
    objects: BTreeMap<u64, Alloc>,
    next: u64,
    used: u64,
    limit: u64,
}

impl Memory {
    pub fn new(limit: u64) -> Self {
        Memory { objects: BTreeMap::new(), next: FIRST, used: 0, limit }
    }

    /// Charge memory that is not an allocation (a frame's registers).
    pub fn charge(&mut self, bytes: u64) -> Result<(), OutOfMemory> {
        // A sum past `u64::MAX` is past every ceiling too.
        let total = self.used.checked_add(bytes).ok_or(OutOfMemory::OverBudget)?;
        if total > self.limit {
            return Err(OutOfMemory::OverBudget);
        }
        self.used = total;
        Ok(())
    }

    pub fn refund(&mut self, bytes: u64) {
        self.used = self.used.saturating_sub(bytes);
    }

    /// A new object of `len` bytes aligned to exactly `align`. `init` fills
    /// its start; the rest is zero when `zeroed`, else unwritten. Nothing is
    /// reserved until the budget has paid for it, and a size the host cannot
    /// provide is refused, never a panic.
    pub fn alloc(
        &mut self,
        len: u64,
        align: u64,
        init: &[u8],
        zeroed: bool,
        constant: bool,
    ) -> Result<u64, OutOfMemory> {
        // A data byte and a mark byte each, plus the record.
        let cost = len.checked_mul(2).and_then(|n| n.checked_add(RECORD)).ok_or(OutOfMemory::Unavailable)?;
        let align = align.max(1);
        // The first odd multiple of `align` not yet handed out.
        let mut base = self.next.checked_next_multiple_of(align).ok_or(OutOfMemory::Unavailable)?;
        if (base / align).is_multiple_of(2) {
            base = base.checked_add(align).ok_or(OutOfMemory::Unavailable)?;
        }
        let next = base.checked_add(len).and_then(|end| end.checked_add(GAP)).ok_or(OutOfMemory::Unavailable)?;
        self.charge(cost)?;
        let fill = if zeroed { WRITTEN } else { mark_of(Poison::Uninitialised) };
        // The host may still not have the bytes. Then nothing was allocated,
        // so the charge goes back.
        let buffers = usize::try_from(len)
            .map_err(|_| OutOfMemory::Unavailable)
            .and_then(|size| Ok((filled(size, 0)?, filled(size, fill)?)));
        let (mut data, mark) = match buffers {
            Ok(buffers) => buffers,
            Err(e) => {
                self.refund(cost);
                return Err(e);
            }
        };
        let start = init.len().min(data.len());
        data[..start].copy_from_slice(&init[..start]);
        self.next = next;
        self.objects.insert(base, Alloc { data, mark, len, live: true, constant, pointers: BTreeMap::new() });
        Ok(base)
    }

    /// End an object's life (a frame returning).
    pub fn kill(&mut self, base: u64) {
        if let Some(a) = self.objects.get_mut(&base) {
            a.live = false;
            let held = a.len.saturating_mul(2).saturating_add(PROVENANCE.saturating_mul(a.pointers.len() as u64));
            self.used = self.used.saturating_sub(held);
            a.data = Vec::new();
            a.mark = Vec::new();
            a.pointers = BTreeMap::new();
        }
    }

    /// The provenance noted for a pointer stored at `p`, or 0.
    pub fn pointer_base(&self, p: Pointer) -> u64 {
        let Some((base, _, _)) = self.object_of(p) else {
            return 0;
        };
        let off = p.addr.checked_sub(base);
        off.and_then(|off| self.objects.get(&base)?.pointers.get(&off).copied()).unwrap_or(0)
    }

    /// Note that the eight bytes just written at `p` hold a pointer derived
    /// from the object at `provenance` (0: none, so nothing to note).
    pub fn keep_pointer(&mut self, p: Pointer, provenance: u64) -> Result<(), OutOfMemory> {
        let Some((base, _, _)) = self.object_of(p) else {
            return Ok(());
        };
        let Some(off) = p.addr.checked_sub(base) else {
            return Ok(());
        };
        if provenance != 0 {
            // The write that came first removed any note here.
            self.charge(PROVENANCE)?;
            if let Some(a) = self.objects.get_mut(&base) {
                a.pointers.insert(off, provenance);
            }
        }
        Ok(())
    }

    /// Drop every note about a pointer that a write of `size` bytes at `off`
    /// of the object at `base` overlaps.
    fn forget_pointers(&mut self, base: u64, off: u64, size: u64) {
        let Some(a) = self.objects.get_mut(&base) else {
            return;
        };
        if size == 0 {
            return;
        }
        let range = off.saturating_sub(7)..off.saturating_add(size);
        let gone: Vec<u64> = a.pointers.range(range).map(|(at, _)| *at).collect();
        for at in &gone {
            a.pointers.remove(at);
        }
        self.used = self.used.saturating_sub(PROVENANCE.saturating_mul(gone.len() as u64));
    }

    /// The `(base, len, live)` of the object `p` belongs to.
    pub fn object_of(&self, p: Pointer) -> Option<(u64, u64, bool)> {
        let entry = if p.base != 0 {
            self.objects.get_key_value(&p.base)
        } else {
            self.objects.range(..=p.addr).next_back().filter(|(b, a)| p.addr - *b < a.len)
        };
        entry.map(|(b, a)| (*b, a.len, a.live))
    }

    /// Check an access of `size` bytes; returns the object's base and offset.
    fn locate(&self, p: Pointer, size: u64, align: u64, write: bool) -> Result<(u64, u64), UbKind> {
        if p.addr < NULL_PAGE {
            return Err(UbKind::NullAccess);
        }
        let (base, len, live) = self.object_of(p).ok_or(UbKind::OutOfBounds)?;
        if !live {
            return Err(UbKind::UseAfterFree);
        }
        let off = p.addr.checked_sub(base).ok_or(UbKind::OutOfBounds)?;
        if off.checked_add(size).is_none_or(|end| end > len) {
            return Err(UbKind::OutOfBounds);
        }
        if !p.addr.is_multiple_of(align.max(1)) {
            return Err(UbKind::Misaligned);
        }
        let alloc = self.objects.get(&base).ok_or(UbKind::OutOfBounds)?;
        if write && alloc.constant {
            return Err(UbKind::StoreToConstant);
        }
        Ok((base, off))
    }

    /// The `size` bytes at `p`. The second value is the poison of the first
    /// unwritten or poisoned byte, if any: the caller decides what that means.
    pub fn read(&mut self, p: Pointer, size: u64, align: u64) -> Result<(&[u8], Option<Poison>), UbKind> {
        let (base, off) = self.locate(p, size, align, false)?;
        let a = self.objects.get(&base).ok_or(UbKind::OutOfBounds)?;
        // `locate` proved `off + size <= len`, and `len` fits a `usize`.
        let range = off as usize..off as usize + size as usize;
        let bad = a.mark[range.clone()].iter().find(|m| **m != WRITTEN).map(|m| POISONED[usize::from(*m - 1)]);
        Ok((&a.data[range], bad))
    }

    pub fn write(&mut self, p: Pointer, bytes: &[u8], align: u64) -> Result<(), UbKind> {
        let size = bytes.len() as u64;
        let (base, off) = self.locate(p, size, align, true)?;
        self.forget_pointers(base, off, size);
        let a = self.objects.get_mut(&base).ok_or(UbKind::OutOfBounds)?;
        let range = off as usize..off as usize + bytes.len();
        a.data[range.clone()].copy_from_slice(bytes);
        a.mark[range].fill(WRITTEN);
        Ok(())
    }

    /// Store poison: the bytes are marked, and whoever observes them faults.
    pub fn write_poison(&mut self, p: Pointer, size: u64, align: u64, why: Poison) -> Result<(), UbKind> {
        let (base, off) = self.locate(p, size, align, true)?;
        self.forget_pointers(base, off, size);
        let a = self.objects.get_mut(&base).ok_or(UbKind::OutOfBounds)?;
        a.mark[off as usize..off as usize + size as usize].fill(mark_of(why));
        Ok(())
    }
}

/// `size` copies of `byte`, or `OutOfMemory::Unavailable` when the host has no room.
fn filled(size: usize, byte: u8) -> Result<Vec<u8>, OutOfMemory> {
    let mut v = Vec::new();
    v.try_reserve_exact(size).map_err(|_| OutOfMemory::Unavailable)?;
    v.resize(size, byte);
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The budget accepts a size the host cannot provide. The refusal must
    /// leave the budget as it was, or later allocations fail for nothing.
    #[test]
    fn a_failed_allocation_is_refunded() {
        let mut memory = Memory::new(u64::MAX);
        assert_eq!(memory.alloc(1 << 62, 8, &[], true, false), Err(OutOfMemory::Unavailable));
        assert_eq!(memory.used, 0);
        assert!(memory.alloc(8, 8, &[], true, false).is_ok());
    }

    /// The two refusals are told apart: the ceiling's, and everything else's.
    #[test]
    fn a_refusal_says_why() {
        let mut memory = Memory::new(1024);
        assert_eq!(memory.alloc(4096, 8, &[], true, false), Err(OutOfMemory::OverBudget));
        assert_eq!(memory.charge(u64::MAX), Err(OutOfMemory::OverBudget));
        assert_eq!(memory.alloc(u64::MAX, 8, &[], true, false), Err(OutOfMemory::Unavailable));
        assert_eq!(memory.used, 0);
    }
}
