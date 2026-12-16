---
category: Rust
---

# A conformance cell is only evidence if the thing it names actually executed: JIT compiled-but-never-run, exit codes masked to 8 bits, and refusals for the wrong reason all passed

The first nib-conformance ledger (#21487) was green in three places where it
proved nothing. A JIT cell was `pass` when functions were *compiled*, but
`JITCore::execute_with_jit` always interprets `main`, so no compiled code ran
(`exec_count` was 0). Native and LLVM cells compared the exit code, `r & 0xFF`,
which hid a backend returning -10 for 246. A refusal row was `refused-ok` for
any `Err`, including `Unsupported("primary: primary")` raised by `true`.

Fix: make the cell measure the thing it names. Read `exec_count`, run the entry
with `JITCore::execute`; compare `r` in-source at full width; accept a refusal
only if its message kind is one the catalogue id allows. Next time, before
trusting a green cell, swap in a deliberately wrong backend (a `NullBackend`, a
wrong constant) and confirm the cell goes red.
