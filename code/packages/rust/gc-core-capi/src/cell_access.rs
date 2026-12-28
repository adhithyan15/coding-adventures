//! Checked native cell access. The runtime owns the cell class and the heap
//! supplies live allocation metadata.

use crate::{collect_before_allocation, with_native_heap};
use gc_core::FlatHeap;

const CELL_CLASS: u8 = 1;
const SLOT_BYTES: usize = core::mem::size_of::<i64>();

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i64)]
enum FieldTrap {
    Bounds = -1,
    Null = -2,
    Type = -8,
}

pub(super) fn alloc_pair() -> i64 {
    collect_before_allocation();
    with_native_heap(|native| {
        if native.cell_pair_kind == 0 {
            native.cell_pair_kind = native.heap.register_kind(&[0, SLOT_BYTES]);
        }
        native
            .heap
            .alloc_with_class(2 * SLOT_BYTES, native.cell_pair_kind, CELL_CLASS) as i64
    })
}

/// Allocate a cell of the requested payload size with conservative tracing.
#[no_mangle]
pub extern "C" fn __twig_gc_alloc_cell(bytes: i64) -> i64 {
    let Ok(bytes) = usize::try_from(bytes) else {
        return 0;
    };
    if bytes == 0 {
        return 0;
    }
    collect_before_allocation();
    with_native_heap(|native| native.heap.alloc_with_class(bytes, 0, CELL_CLASS) as i64)
}

/// Resolve a complete slot in a live cell. The caller holds the heap lock
/// until it has finished accessing the returned pointer.
fn checked_field(heap: &FlatHeap, base: i64, index: i64) -> Result<*mut i64, FieldTrap> {
    if base == 0 {
        return Err(FieldTrap::Null);
    }
    let base = usize::try_from(base as u64).map_err(|_| FieldTrap::Type)?;
    let allocation = heap.allocation_at_base(base).ok_or(FieldTrap::Type)?;
    if allocation.class != CELL_CLASS {
        return Err(FieldTrap::Type);
    }
    let index = usize::try_from(index).map_err(|_| FieldTrap::Bounds)?;
    if index >= allocation.size / SLOT_BYTES {
        return Err(FieldTrap::Bounds);
    }
    // SAFETY: the aligned payload contains the complete slot at this index.
    Ok(unsafe { allocation.payload.cast::<i64>().add(index) })
}

/// Load a word to `result` and return zero, or return the negative LANG83
/// trap ID and leave `result` unchanged.
///
/// # Safety
/// `result` must point to a writable, aligned `i64` outside the collector heap.
#[no_mangle]
pub unsafe extern "C" fn __gc_load_field(base: i64, index: i64, result: *mut i64) -> i64 {
    with_native_heap(|native| match checked_field(&native.heap, base, index) {
        Ok(field) => {
            // SAFETY: the field is live under the heap lock. The caller
            // supplies the writable result slot, separate from the heap.
            unsafe { result.write(field.read()) };
            0
        }
        Err(trap) => trap as i64,
    })
}

/// Store a full word and apply the write barrier, or return the negative
/// LANG83 trap ID without changing the heap.
#[no_mangle]
pub extern "C" fn __gc_store_field(base: i64, index: i64, value: i64) -> i64 {
    with_native_heap(|native| match checked_field(&native.heap, base, index) {
        Ok(field) => {
            // SAFETY: the field and its parent are live under the heap lock.
            // The barrier accepts arbitrary child words and resolves them
            // against the heap before following any reference.
            unsafe {
                field.write(value);
                native.heap.write_barrier(base as usize, value as usize);
            }
            0
        }
        Err(trap) => trap as i64,
    })
}

#[cfg(test)]
#[path = "cell_access_tests.rs"]
mod tests;
