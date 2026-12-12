---
category: Rust
---

# An offline Cargo run can be blocked by a missing cached workspace dependency

A fresh, dedicated target directory does not imply that every locked registry
crate is already in Cargo's cache. An `--offline` build can fail before
compilation with a missing-crate error even when the workspace lockfile is
present. Use offline mode when the task requires no network; otherwise let
Cargo use its configured registry access, and distinguish dependency-fetch
failures from source or test failures.
