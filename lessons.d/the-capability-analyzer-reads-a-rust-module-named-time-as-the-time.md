---
category: Rust
---

# The capability analyzer reads a Rust module named time as the time:read capability

A pure `no_std` crate with its own injected `Timebase` trait in `mod time;`
failed `ca_capability_analyzer --dir` with `CAP001: Undeclared capability
'time:read:*'` on every use of `time::Timebase`, although nothing read a clock.
The analyzer matches the path segment. The fix was to rename the module to
`clock`. Do not name a module of your own `time` (and suspect the same of other
`std` module names) in a crate that declares no capability; run the analyzer
before committing.
