---
category: Rust
---

# Cargo fmt rejects cargo-level --locked

**What went wrong.** A focused Rust validation command passed `--locked` to
`cargo fmt`. Unlike Cargo build, test, or Clippy commands, `cargo fmt` rejects that
Cargo-level option with `unexpected argument '--locked'`; formatting never started.

**Fix.** Run `cargo fmt -p <package> -- --check`. The arguments after `--` belong
to rustfmt. Keep `--locked` on the build/test/clippy commands that resolve the
lockfile.

**Next time.** Treat `cargo fmt` as a separate command with its own supported
options; do not mechanically copy Cargo build flags onto it.
