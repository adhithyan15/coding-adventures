---
category: Repo policy / workflow reminders
---

# Sparse path selection must be verified against materialized files

In the NN60 sparse worktree at `fbecb4162a8f8877b37f2a59299665e0e9f40c3b`,
`git read-tree HEAD` and `git read-tree -mu HEAD` both returned zero while the
23 Git-selected paths were still absent. After confirming that the index
matched HEAD, no staged or untracked paths existed, and every absent path was
inside the exact non-cone rule set, an explicit NUL-delimited restore from the
pinned commit materialized those tracked paths; each resulting blob and mode
was checked against the tree and the worktree was clean.

A later sparse-rule expansion selected 391 paths. It left 367 absent entries
marked skip-worktree while `git status` remained clean. An explicit
`git restore --worktree --pathspec-from-file=... --pathspec-file-nul` returned
1. Its Git stderr was not captured, so the failure's internal cause is
unknown; no retry or further hydration was performed in that step.

Before a package test in a no-checkout worktree, use Git's own sparse-rule
matcher to enumerate the selected closure, verify the per-worktree patterns
and config, check selected file existence and exact tree blob/mode, and measure
both byte and inode reserves. A clean status or successful `read-tree -mu`
alone does not prove the selected files are present. If an explicit restore
fails, capture its actual stderr and stop; do not infer a cause or broaden the
checkout with reset, force, or cleanup. Restore only a verified NUL path list
of absent selected tracked entries, and verify every selected path and clean
status afterward.
