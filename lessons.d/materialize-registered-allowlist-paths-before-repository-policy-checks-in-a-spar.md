---
category: Repo policy / workflow reminders
---

# Materialize registered allowlist paths before repository policy checks in a sparse worktree

The Rosie syntax worktree selected the Rust packages but omitted seven native
crate directories under Dart and Wasm. CI-S17 then reported their existing
allowlist entries as no longer needed. That was missing local input, not an
upstream policy change or permission to shrink the allowlist.

Read every reported path and materialize those unchanged directories in the
worktree-local sparse selection, then rerun the same check. Do not change a
shared allowlist to make an incomplete checkout appear compliant. Report
sparse inventory scope separately from package tests.
