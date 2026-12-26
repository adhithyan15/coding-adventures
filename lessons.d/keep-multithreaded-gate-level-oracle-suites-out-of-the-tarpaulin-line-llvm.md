---
category: Testing & coverage
---

# Keep multithreaded gate-level oracle suites out of the tarpaulin line; llvm coverage counters make them run for many minutes

In `ingot4x-isa` (ING04 K1) the first coverage line was `cargo tarpaulin --release --lib --tests
--engine llvm`. The footprint and fuzz suites drive `intel4004-gatelevel` from several threads;
release runs take about 10 s each, but under tarpaulin the first test hit the default 60 s
timeout, and with `--timeout 600` the run was still in the fuzz after 10 minutes. The likely
cause (not measured) is many threads updating the same llvm coverage counters in the gate code.

Name the suites on the coverage line (`--test model --test symbolic ...`) and leave the heavy
differential suites to `cargo test --release`. Check the number first: here the four light
suites gave 98.78% of the crate's lines (1054 of 1067) in under a minute.
