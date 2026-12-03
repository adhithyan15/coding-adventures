---
category: Rust
---

# A required package BUILD can fail on a new test-only Clippy warning

CI's required package gate failed on a strict Clippy lint in the new
`board-vm-loopback` 300-cycle ownership regression test. The package BUILD's
`cargo test` command passed, but the repository build executor also runs
`cargo clippy --all-targets -- -D warnings`; that added check rejects test-target
warnings as errors.

When CI names a strict Clippy lint in a required package, treat it as a blocking
failure even when the package's BUILD file does not spell out the Clippy command.
Fix the flagged test or production code without weakening the lint gate, then
run both the package BUILD recipe and the executor's strict all-targets Clippy
step. Preserve the original ordering and ownership assertions when changing the
iteration style.
