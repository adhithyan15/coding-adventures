---
category: Rust
---

# Run rustfmt checks from the Cargo workspace root and scope them to the touched package

A workspace-wide `cargo fmt --all -- --check` from the Rust monorepo root scanned
hundreds of unrelated crates and reported their pre-existing format differences,
which produced enormous noisy output and obscured the package validation being
performed. Also keep helper-script paths relative to the repository root when
switching into a nested Cargo workspace directory.

Run `cargo fmt -p <package> -- --check` from the Rust workspace root, or invoke
`rustfmt --check` directly on the touched source file. Keep package edits and
validation commands scoped to the package under change.

The repository itself is not the Cargo workspace root: use
`code/packages/rust` as the working directory for `cargo fmt` and `cargo test`.
Run repository-relative Python helpers in a separate command from the repository
root; do not combine them under one implicit working directory.

For a mutation control, a passing filtered `cargo test` command is not proof the
assertion ran: `--exact` requires the fully qualified module path. Confirm the
log reports one test executed and the intended test name before treating an
expected mutant failure as a valid negative control.

Cargo test runners for this repository may place the executable in
`target/debug/build/<crate-hash>/out/` instead of `target/debug/deps/`. Discover
the actual binary from the test runner output or search the complete target tree
before passing it to `llvm-cov`.
