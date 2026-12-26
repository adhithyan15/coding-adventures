---
category: Testing & coverage
---

# cargo-tarpaulin 0.37.4 made --timeout apply to the LLVM engine, so a newer local tarpaulin can time out where CI's pinned 0.37.2 passes

`ingot4-netlist`'s BUILD failed at its tarpaulin step with "Timed out waiting
for test response" 60 s after `test_seq` started, on a local cargo-tarpaulin
0.38.1. CI pins 0.37.2 and built the package (run 51857866006, jobs
160418697760, 160418697833 and 160418697875).

Both versions default `--timeout` to 60 s (`src/config/mod.rs`, `unwrap_or(60)`)
and share the check in `src/statemachine/mod.rs`, which only fires when `wait()`
returns "not finished yet". For the LLVM engine
(`src/statemachine/instrumented.rs`):

- 0.37.2 and 0.37.3 call the blocking `child.wait()`, which never returns "not
  finished yet", so the timeout is never reached;
- 0.37.4 and later poll with `child.try_wait()`, so it applies to each test
  binary. The 0.37.4 changelog entry reads "LLVM engine tests now respect
  `--timeout` argument".

Reproduced with a one-test crate that only sleeps: under `--engine llvm`, 0.37.2
passed a 20 s test with `--timeout 5` and a 75 s test with the default, while
0.38.1 failed both, after 5 s and 60 s of waiting.

`test_seq` took 38-49 s without coverage and 1274-1499 s with it on a shared
4-core container, far past 60 s.

Give such a crate an explicit `--timeout` sized from a measured coverage run,
and compare `cargo tarpaulin --version` with CI's pin before blaming a branch
for a timeout. Whoever raises CI's pin to 0.37.4 or later must first give every
slow LLVM-engine step its own `--timeout`.
