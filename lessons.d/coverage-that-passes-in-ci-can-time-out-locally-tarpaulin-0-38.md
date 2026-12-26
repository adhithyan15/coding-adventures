---
category: Testing & coverage
---

# Coverage that passes in CI can time out locally: tarpaulin 0.38 enforces --timeout on the LLVM engine and CI's 0.37.2 does not

`ingot4-netlist`'s BUILD failed at its tarpaulin step on plain main with "Timed
out waiting for test response", while CI (which pins cargo-tarpaulin 0.37.2)
stayed green. In 0.37.2 the LLVM state machine blocks in `child.wait()`, so the
60 s default is never checked. 0.38.1 polls with `try_wait()` and applies it to
each test binary.

Instrumented simulation loops also run far slower than `cargo test` suggests:
`test_seq` took 39-57 s plain and about 1300-1500 s under coverage, about 21x
of it visible with a single thread.

Give such a crate an explicit `--timeout` sized from a measured coverage run,
and compare `cargo tarpaulin --version` with CI's pin before blaming a branch
for a timeout.
