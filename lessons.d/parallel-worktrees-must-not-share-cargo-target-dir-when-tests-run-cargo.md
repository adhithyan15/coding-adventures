---
category: Rust
---

# Parallel worktrees must not share CARGO_TARGET_DIR when tests run CARGO_BIN_EXE binaries

**What happened.** Several agent worktrees were pointed at one shared `CARGO_TARGET_DIR` to save disk. Cargo keys artifacts by package and profile, not by worktree path, so concurrent builds of the same crate (for example `adj-lang-cli`) from different branches overwrote the one `target/debug/adj-lang-cli`. Integration tests that launch the binary through `env!("CARGO_BIN_EXE_adj-lang-cli")` then ran against another worktree's code: a fix could appear to pass or fail because of a different branch's binary, and results were non-reproducible.

**Fix.** Give each worktree its own target directory (`CARGO_TARGET_DIR=<scratch>/target-<task>`) and rebuild from scratch before trusting any e2e result. Sharing is only safe if `cargo build` is serialised and no test runs overlap, which is hard to guarantee, so prefer one directory per worktree and delete it when the PR merges.

**Do differently.** Treat `CARGO_BIN_EXE_*` tests as depending on the target directory's contents. When an e2e result is surprising, check which binary actually ran before debugging the code.
