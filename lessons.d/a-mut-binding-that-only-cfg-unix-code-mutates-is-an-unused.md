---
category: Cross-platform & Windows BUILD_windows
---

# A mut binding that only cfg(unix) code mutates is an unused mut on Windows

PR #22656 failed in the Windows CI job (`build (windows-2025)`). The error was `error: variable does not need to be mutable` at `code/packages/rust/chief-of-staff-daemon-credential/src/lib.rs:182`, under `-D unused-mut`, which `-D warnings` implies.

What went wrong: a test helper bound `let mut builder = fs::DirBuilder::new();` on every platform. The only call that mutated it was a `#[cfg(unix)]` statement, `DirBuilderExt::mode(&mut builder, 0o700)`. On Linux and macOS that statement uses the `mut`, so nothing warns. On Windows the statement is compiled out, the `mut` is unused, and the lint is fatal.

The fix: build the value in a `#[cfg(unix)] let builder = { let mut builder = ...; ...mode(...); builder };` block, and bind it plainly in a `#[cfg(not(unix))] let builder = ...;`. The `mut` then exists only where it is used.

What to do differently: when a `cfg`-gated statement is the only thing that mutates a binding, gate the `mut` the same way. Clippy on Linux cannot catch this. Run `rustup target add x86_64-pc-windows-gnu`, then `cargo clippy --all-targets --target x86_64-pc-windows-gnu -p <crate> -- -D warnings`. Crates that build C code for Windows (such as `aws-lc-sys`) need a MinGW toolchain for this, so check the changed leaf crate on its own. This is the `mut` cousin of the lessons on helpers and imports that are used only by `#[cfg(unix)]` tests.
