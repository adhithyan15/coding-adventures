---
category: Rust
---

# A resident-set high-water mark cannot measure a later phase's allocations

**What went wrong.** To check that `hnl-builder`'s flat ledger covers what
`Netlist::flatten()` really allocates, I reset `VmHWM` (write 5 to
`/proc/self/clear_refs`) just before `flatten()` and read it after. It
reported 1 MB for a call that a counting allocator showed holding 28 MB.
`flatten()` reused heap the builder had already freed: glibc keeps freed
small blocks resident, so the resident set barely moves. A test built on
that figure would have passed against the very bug it was written for.

**Fix.** `tests/flat_ledger_alloc.rs` installs a counting `#[global_allocator]`
that wraps `System` and records live bytes and their peak (each block
priced as `max(32, r16(size + 8))`). It measures `peak - live_before` around
the call, then asserts that a limit one byte below that is refused. The
capability analyzer skips `tests/`, `examples/` and `benches/` at the
package root, so the `unsafe impl GlobalAlloc` does not affect the crate's
"no unsafe" certificate. Keep every measurement in one `#[test]` function,
because the counter is process-wide.

**Next time.** `VmHWM`/`VmRSS` are the right gauge for a whole-process bar
("stays under 256 MB"). They are the wrong gauge for "how much did this one
call allocate" when anything was freed earlier in the process. Before
trusting a memory test, run it against the unfixed code and see it fail.
