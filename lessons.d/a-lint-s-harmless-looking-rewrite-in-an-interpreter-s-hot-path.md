---
category: Compiler / VM / language pipeline
---

# A lint's harmless-looking rewrite in an interpreter's hot path can change its machine code: re-measure, and record the loop's size

**What happened.** The Board VM runtime's eight-byte-slot change was profiled
on an ESP32 at 1,638 cycles per GPIO write (`toggle`). Before committing, clippy's
`mem_replace_with_default` asked for `mem::take(&mut entry)` in place of
`mem::replace(&mut entry, ByteBuffer::empty())`. The two mean the same thing, so
the commit message and changelog kept the 1,638 figure. The full benchmark run
then measured 1,794 over 30 trials. `ByteBuffer::default()` was not inlined at
opt-level "s", and the dispatch loop grew from 5,208 to 5,391 bytes.

**How it was found.** The run disagreed with the profile by 10%, on a
measurement that is otherwise identical trial to trial. Comparing symbol sizes
(`nm -S`) of the profiled and committed images showed the loop had changed.
Restoring the old line in a separate worktree brought back 0x1458 bytes, and
diffing the disassembly (instruction bytes only, since the crate hash in the
symbol names changes with the checkout path) found the one source line.

**Fix.** `#[inline(always)]` on `ByteBuffer::default`. The loop's instructions
are byte-identical to the profiled build's again, and it measures 1,638 again.

**Do differently.**
- Any edit to code inside the interpreter's hot path, including lint fixes,
  formatting-driven restructuring and refactors that "mean the same thing",
  needs a re-measurement, or at least a size check of the hot functions against
  the profiled build, before a number is quoted for it.
- The bench's `footprint.txt` now records `interpreter_loop_bytes` for live and
  embedded images, so a run of different code is visible in its own record.
- When a commit quotes a measurement, it names the build that was measured. If
  anything changed after that build, re-measure before committing.

