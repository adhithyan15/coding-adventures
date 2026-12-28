---
category: Rust
---

# Resolve task toolchain paths and policy script names before invoking checks

This task's Rust toolchain was installed outside the shell's default PATH. A
formatting invocation without the task environment failed before checking code,
and guessing a policy script name also failed. Resolve installed tool paths and
tracked script names first, then use the same explicit environment for every
check. Scope formatting to the changed package: `cargo fmt --all --check` scans
unrelated workspace packages and can produce a large stream of existing diffs.
