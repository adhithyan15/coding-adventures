---
category: Repo policy / workflow reminders
---

# Initialize the index before committing from a no-checkout sparse worktree

Creating a worktree with `git worktree add --no-checkout` and then setting sparse
patterns did not populate its index from the starting commit. Adding one new
specification and committing therefore recorded every missing tracked path as
deleted. This affected only an unpublished local experiment; no remote branch
received the broken tree.

Restore the index from the intended base with `git read-tree --reset <base>`,
reapply sparse patterns, and add only the intended paths. Before committing,
inspect `git diff --cached <base> --name-status` and its stat; require the exact
expected file set. The unpublished commit was then amended to the verified
single-file tree. Never use this repair to rewrite a published commit. Also
check the supported options of `sparse-checkout add`: it inherits the existing
mode and does not accept `--no-cone` on this Git version.
