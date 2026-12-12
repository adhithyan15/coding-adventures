---
category: Rust
---

# Runtime overflow probes beat unstable overflow-check cfg flags

The compiler rejected `cfg!(overflow_checks)` as an unstable configuration
option while building the `vos-link` integration test. To verify that a
command-scoped `profile.test.opt-level=3` override keeps overflow checks on,
run a tiny dependency-free Cargo probe with that exact configuration. Put a
runtime value through `std::hint::black_box`, perform overflowing arithmetic
inside `catch_unwind`, and assert that it panics. The probe also checks
`cfg!(debug_assertions)` and that `debug_assert!` executes. Run it in an
isolated target directory and remove inherited `CARGO_TARGET_DIR` so nested
Cargo does not contend with or reuse the parent build.
