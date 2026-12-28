//! A flat, little-endian, bounds-checked address space.
//!
//! The simulator is itself a sandbox: every access is range-checked, so a buggy
//! emitted program faults cleanly ([`Trap::MemoryFault`]) instead of touching
//! host memory. The address space holds three regions the harness lays out:
//!
//! ```text
//!   0x0000…              code region (loaded function bytes)
//!   heap_base …          bump heap (backs __twig_alloc_bytes)
//!   … stack_top          stack (rsp starts near the top, grows down)
//! ```
//!
//! x86 is little-endian, matching the host byte order we read/write with.

use std::collections::BTreeMap;

use crate::trap::Trap;

#[derive(Debug, Clone)]
enum TypedAllocation {
    ByteBuffer(u64),
    Cell(u64),
}

/// A flat byte-addressable memory.
#[derive(Debug, Clone)]
pub struct Memory {
    bytes: Vec<u8>,
    /// Next free heap offset (monotonic bump allocator for `__twig_alloc_bytes`).
    heap_next: u64,
    heap_end: u64,
    wrapping: bool,
    typed_allocations: BTreeMap<u64, TypedAllocation>,
}

impl Memory {
    /// Create a `size`-byte address space with a heap window `[heap_base, heap_end)`.
    pub fn new(size: usize, heap_base: u64, heap_end: u64) -> Memory {
        Memory {
            bytes: vec![0; size],
            heap_next: heap_base,
            heap_end,
            wrapping: false,
            typed_allocations: BTreeMap::new(),
        }
    }

    /// Create a fixed-size architectural address space whose accesses wrap.
    pub fn new_wrapping(size: usize) -> Memory {
        Memory {
            bytes: vec![0; size],
            heap_next: 0,
            heap_end: 0,
            wrapping: true,
            typed_allocations: BTreeMap::new(),
        }
    }

    /// Total size in bytes.
    pub fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    /// Return an immutable snapshot of every memory byte.
    pub fn snapshot(&self) -> Vec<u8> {
        self.bytes.clone()
    }

    /// Replace every memory byte without changing the address-space mode.
    pub fn restore_bytes(&mut self, bytes: &[u8]) -> Result<(), Trap> {
        if bytes.len() != self.bytes.len() {
            return Err(Trap::MemoryFault(bytes.len() as u64));
        }
        self.bytes.copy_from_slice(bytes);
        Ok(())
    }

    /// Copy `data` to `addr` (used to load the code region). Panics only on a
    /// programming error in the harness (load past the end), not on guest input.
    pub fn write_block(&mut self, addr: u64, data: &[u8]) -> Result<(), Trap> {
        let end = addr
            .checked_add(data.len() as u64)
            .ok_or(Trap::MemoryFault(addr))?;
        if end > self.size() {
            return Err(Trap::MemoryFault(addr));
        }
        self.bytes[addr as usize..end as usize].copy_from_slice(data);
        Ok(())
    }

    fn check(&self, addr: u64, width: u64) -> Result<usize, Trap> {
        let end = addr.checked_add(width).ok_or(Trap::MemoryFault(addr))?;
        if end > self.size() {
            return Err(Trap::MemoryFault(addr));
        }
        Ok(addr as usize)
    }

    /// Read a `width`-byte (1/2/4/8) little-endian value, zero-extended to u64.
    pub fn load(&self, addr: u64, width: u8) -> Result<u64, Trap> {
        if self.wrapping {
            let mut value = 0;
            for byte in 0..width as usize {
                let index = addr.wrapping_add(byte as u64) % self.size();
                value |= u64::from(self.bytes[index as usize]) << (8 * byte);
            }
            return Ok(value);
        }
        let i = self.check(addr, width as u64)?;
        let mut v = 0u64;
        for b in 0..width as usize {
            v |= (self.bytes[i + b] as u64) << (8 * b);
        }
        Ok(v)
    }

    /// Write the low `width` bytes of `val` little-endian to `addr`.
    pub fn store(&mut self, addr: u64, width: u8, val: u64) -> Result<(), Trap> {
        if self.wrapping {
            for byte in 0..width as usize {
                let index = addr.wrapping_add(byte as u64) % self.size();
                self.bytes[index as usize] = (val >> (8 * byte)) as u8;
            }
            return Ok(());
        }
        let i = self.check(addr, width as u64)?;
        for b in 0..width as usize {
            self.bytes[i + b] = (val >> (8 * b)) as u8;
        }
        Ok(())
    }

    /// Allocate a tracked byte buffer, distinct even when its length is zero.
    pub(crate) fn alloc_byte_buffer(&mut self, len: i64) -> Result<u64, Trap> {
        let len = u64::try_from(len).map_err(|_| Trap::LanguageTrap("Trap.Bounds"))?;
        let base = self.alloc(len.max(1))?;
        self.typed_allocations.insert(base, TypedAllocation::ByteBuffer(len));
        Ok(base)
    }

    /// Resolve a byte-buffer index independently of the flat address space.
    pub(crate) fn byte_buffer_address(&self, base: u64, index: u64) -> Result<u64, Trap> {
        if base == 0 {
            return Err(Trap::LanguageTrap("Trap.Null"));
        }
        let Some(TypedAllocation::ByteBuffer(len)) = self.typed_allocations.get(&base) else {
            return Err(Trap::LanguageTrap("Trap.Type"));
        };
        if index >= *len {
            return Err(Trap::LanguageTrap("Trap.Bounds"));
        }
        // The bump allocator checked base + len on allocation.
        Ok(base + index)
    }

    /// Allocate a cell with a byte size independent of its tracing layout.
    pub(crate) fn alloc_cell(&mut self, bytes: i64) -> Result<u64, Trap> {
        if bytes <= 0 {
            return Ok(0);
        }
        let bytes = bytes as u64;
        let base = self.alloc(bytes)?;
        self.typed_allocations.insert(base, TypedAllocation::Cell(bytes));
        Ok(base)
    }

    /// Resolve a cell slot only after checking its allocation class and size.
    pub(crate) fn field_address(&self, base: u64, index: u64) -> Result<u64, Trap> {
        if base == 0 {
            return Err(Trap::LanguageTrap("Trap.Null"));
        }
        let Some(TypedAllocation::Cell(bytes)) = self.typed_allocations.get(&base) else {
            return Err(Trap::LanguageTrap("Trap.Type"));
        };
        if index >= *bytes / 8 {
            return Err(Trap::LanguageTrap("Trap.Bounds"));
        }
        Ok(base + index * 8)
    }

    /// Allocate the full array before writing its header to simulated memory.
    pub fn alloc_array(&mut self, count: i64, width: i64) -> Result<u64, Trap> {
        if count < 0 {
            return Err(Trap::LanguageTrap("Trap.Bounds"));
        }
        if !matches!(width, 1 | 2 | 4 | 8) {
            return Err(Trap::LanguageTrap("Trap.Type"));
        }
        let bytes = count
            .checked_mul(width)
            .and_then(|payload| payload.checked_add(8))
            .ok_or(Trap::MemoryFault(self.heap_next))?;
        let base = self.alloc(bytes as u64)?;
        self.store(base, 8, count as u64)?;
        Ok(base)
    }

    /// The bump-allocator behind `__twig_alloc_bytes(n)` — reserve `n` zeroed
    /// bytes (memory is zero-initialised) and return the base pointer, or a fault
    /// when the heap window is exhausted. 8-byte aligned so array headers/elements
    /// are naturally aligned.
    pub fn alloc(&mut self, n: u64) -> Result<u64, Trap> {
        let base = (self.heap_next + 7) & !7;
        let end = base.checked_add(n).ok_or(Trap::MemoryFault(base))?;
        if end > self.heap_end {
            return Err(Trap::MemoryFault(base));
        }
        self.heap_next = end;
        Ok(base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_store_little_endian() {
        let mut m = Memory::new(64, 32, 48);
        m.store(0, 8, 0x1122_3344_5566_7788).unwrap();
        assert_eq!(m.load(0, 8).unwrap(), 0x1122_3344_5566_7788);
        assert_eq!(m.load(0, 1).unwrap(), 0x88); // low byte first
        assert_eq!(m.load(0, 4).unwrap(), 0x5566_7788);
    }

    #[test]
    fn out_of_range_faults() {
        let m = Memory::new(16, 0, 0);
        assert!(matches!(m.load(12, 8), Err(Trap::MemoryFault(_))));
    }

    #[test]
    fn byte_buffers_enforce_allocation_bounds_and_kind() {
        let mut mem = Memory::new(128, 32, 96);
        let raw = mem.alloc(3).unwrap();
        let empty = mem.alloc_byte_buffer(0).unwrap();
        let bytes = mem.alloc_byte_buffer(3).unwrap();
        assert_eq!(mem.byte_buffer_address(bytes, 2), Ok(bytes + 2));
        assert_eq!(mem.byte_buffer_address(bytes, 3), Err(Trap::LanguageTrap("Trap.Bounds")));
        assert_eq!(mem.byte_buffer_address(bytes, u64::MAX), Err(Trap::LanguageTrap("Trap.Bounds")));
        assert_eq!(mem.byte_buffer_address(empty, 0), Err(Trap::LanguageTrap("Trap.Bounds")));
        assert_eq!(mem.byte_buffer_address(raw, 0), Err(Trap::LanguageTrap("Trap.Type")));
        assert_eq!(mem.byte_buffer_address(0, 0), Err(Trap::LanguageTrap("Trap.Null")));
    }

    #[test]
    fn bump_alloc_is_aligned_and_bounded() {
        let mut m = Memory::new(128, 32, 64);
        let a = m.alloc(3).unwrap();
        assert_eq!(a, 32);
        let b = m.alloc(8).unwrap();
        assert_eq!(b, 40, "8-byte aligned bump past the 3-byte alloc");
        assert!(m.alloc(1000).is_err(), "heap window exhausted → fault");
    }
}
