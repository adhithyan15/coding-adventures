---
category: Rust
---

# AtomicU64::fetch_update is deprecated on the CI toolchain and try_update is missing locally; write the CAS loop by hand

PR #21102 (hnl-builder) passed clippy locally on Cargo/rustc 1.97 and then
failed on CI, whose runners had moved to Rust 1.100. In 1.100
`AtomicU64::fetch_update` is deprecated ("renamed to `try_update`"), and the
crate's BUILD runs `cargo clippy -- -D warnings`, so the deprecation became a
hard error on Windows. The Linux shard printed the same warning but failed
first on another 1.100 change: the release test that located
`examples/worst_case` by climbing two directories from the test binary (see
the lesson on Cargo's build-dir layout).

Fix: write the compare-and-swap loop by hand (`load`, `checked_add(1)?`,
`compare_exchange_weak`, retry with the value seen). It compiles warning-free
on both toolchains, and the same exhaustion unit test still pins its
never-wraps behaviour. Switching to `try_update` would have broken the local
1.97 build.

Do differently: when a CI log shows a deprecation warning that local builds
do not, assume CI runs a newer toolchain and pick a form that both accept.
Read every warning in a failing log, not only the first `FAILED` line,
because `-D warnings` turns the next one into the next failure. Locate built
artefacts by searching from the test binary (stopping at the profile
directory), never with a fixed number of `parent()` calls.
