---
category: Rust
---

# Worktrees sharing one CARGO_TARGET_DIR can silently link another worktree's stale build of a path crate

**What went wrong.** Several worktrees of this repo were built with the same
`CARGO_TARGET_DIR`. Cargo hashes an in-workspace path crate by its
workspace-relative path, so `nib-iir-compiler` in worktree A and in worktree B
get the same artifact hash. Freshness is decided by mtimes. Worktree A's
sources were older than the build B had just written, so Cargo kept B's rlib.

B lacked a fix that A carried. A's `lang-aot` matrix test therefore linked B's
pre-fix compiler. It reported `(a + b)` compiling to `ret a`, a bug A had
already fixed. Meanwhile `cargo test -p nib-iir-compiler` in A rebuilt the
crate and passed. The two disagreed about the same source file, and Windows CI
(a clean target dir) disagreed with the local run.

**Fix.** `touch` the sources of the path crates that differ between worktrees,
or give each worktree its own target dir. Then rerun.

**Do differently.**
- Give each worktree its own `CARGO_TARGET_DIR` when worktrees carry
  different versions of the same crate.
- When a local result contradicts both a crate's own unit test and a clean CI
  run, suspect a stale artifact before suspecting the code: look for several
  `lib<crate>-*.rlib` under the target dir.
- Never trust a cross-crate test result produced in a shared target dir
  right after switching worktrees.

