//! Memory with provenance (LANG110 SM29).
//!
//! ```text
//!   0x0000  null page: every access is NullAccess
//!   0x10000000 ┌──────────┐ gap ┌──────┐ gap ┌──────── … addresses only go up
//!              │ @global  │ 16+ │alloca│ 16+ │ heap
//!              └──────────┘     └──────┘     └────────
//! ```
//!
//! Every object is one *allocation* with its own bytes and one mark per byte:
//! written, never written, or poison. An address is never handed out twice, so
//! a pointer into a returned-from frame is caught for ever.
//!
//! A [`Pointer`] carries the base of the allocation it was derived from, so
//! walking off one object into the next is out of bounds even though the
//! address is mapped. A pointer made from an integer has no provenance and is
//! resolved by address when used, which is weaker than LLVM (§4).

use std::collections::BTreeMap;

use crate::error::{Poison, UbKind};

/// The first address handed out.
const FIRST: u64 = 0x1000_0000;
/// Charged for every allocation ever made, live or dead: its record stays.
const RECORD: u64 = 96;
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
}

/// Why an allocation was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutOfMemory;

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
        let total = self.used.checked_add(bytes).ok_or(OutOfMemory)?;
        if total > self.limit {
            return Err(OutOfMemory);
        }
        self.used = total;
        Ok(())
    }

    pub fn refund(&mut self, bytes: u64) {
        self.used = self.used.saturating_sub(bytes);
    }

    /// A new object of `len` bytes. `init` fills its start; the rest is zero
    /// when `zeroed`, else unwritten. Nothing is reserved until the budget has
    /// paid for it.
    pub fn alloc(&mut self, len: u64, init: &[u8], zeroed: bool, constant: bool) -> Result<u64, OutOfMemory> {
        // A data byte and a mark byte each, plus the record.
        let cost = len.checked_mul(2).and_then(|n| n.checked_add(RECORD)).ok_or(OutOfMemory)?;
        self.charge(cost)?;
        let size = usize::try_from(len).map_err(|_| OutOfMemory)?;
        let mut data = vec![0u8; size];
        data[..init.len().min(size)].copy_from_slice(&init[..init.len().min(size)]);
        let fill = if zeroed { WRITTEN } else { mark_of(Poison::Uninitialised) };
        let base = self.next;
        // 16-aligned, with a gap so one-past-the-end is nobody else's start.
        self.next = base + (len + 16).next_multiple_of(16);
        self.objects.insert(base, Alloc { data, mark: vec![fill; size], len, live: true, constant });
        Ok(base)
    }

    /// End an object's life (a frame returning).
    pub fn kill(&mut self, base: u64) {
        if let Some(a) = self.objects.get_mut(&base) {
            a.live = false;
            self.used = self.used.saturating_sub(a.len * 2);
            a.data = Vec::new();
            a.mark = Vec::new();
        }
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

    /// Check an access of `size` bytes; returns the object and offset.
    fn locate(&mut self, p: Pointer, size: u64, align: u64, write: bool) -> Result<(&mut Alloc, usize), UbKind> {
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
        let alloc = self.objects.get_mut(&base).ok_or(UbKind::OutOfBounds)?;
        if write && alloc.constant {
            return Err(UbKind::StoreToConstant);
        }
        Ok((alloc, off as usize))
    }

    /// The `size` bytes at `p`. The second value is the poison of the first
    /// unwritten or poisoned byte, if any: the caller decides what that means.
    pub fn read(&mut self, p: Pointer, size: u64, align: u64) -> Result<(&[u8], Option<Poison>), UbKind> {
        let (a, off) = self.locate(p, size, align, false)?;
        let range = off..off + size as usize;
        let bad = a.mark[range.clone()].iter().find(|m| **m != WRITTEN).map(|m| POISONED[usize::from(*m - 1)]);
        Ok((&a.data[range], bad))
    }

    pub fn write(&mut self, p: Pointer, bytes: &[u8], align: u64) -> Result<(), UbKind> {
        let (a, off) = self.locate(p, bytes.len() as u64, align, true)?;
        a.data[off..off + bytes.len()].copy_from_slice(bytes);
        a.mark[off..off + bytes.len()].fill(WRITTEN);
        Ok(())
    }

    /// Store poison: the bytes are marked, and whoever observes them faults.
    pub fn write_poison(&mut self, p: Pointer, size: u64, align: u64, why: Poison) -> Result<(), UbKind> {
        let (a, off) = self.locate(p, size, align, true)?;
        a.mark[off..off + size as usize].fill(mark_of(why));
        Ok(())
    }
}
