//! LANG110 SM30: what a column makes of a full heap on `sim/llvm`.
//!
//! The LLVM machine's allocator never collects, so `Limit(Memory)` alone says
//! nothing about the back end: the real program might have collected and gone
//! on. Each column that runs the machine asks [`heap_full`] here, so the rule
//! is written once.
//!
//! | oracle ends at a heap limit? | the cell is |
//! |------------------------------|-------------|
//! | no | `unmodelled`, detail [`NO_GC`]: never a pass, never a back-end failure |
//! | yes | agreement: both ran out of heap |

#![allow(dead_code)] // each test binary uses a subset of these helpers

/// The `detail` of the `unmodelled` cell.
pub const NO_GC: &str = "no-gc";

/// Judge a `Limit(Memory)` ending. `Ok` means the machine agrees with the
/// oracle; `Err` is the reason the cell is `unmodelled`.
pub fn heap_full(oracle_ends_at_heap_limit: bool) -> Result<(), &'static str> {
    if oracle_ends_at_heap_limit {
        Ok(())
    } else {
        Err(NO_GC)
    }
}
