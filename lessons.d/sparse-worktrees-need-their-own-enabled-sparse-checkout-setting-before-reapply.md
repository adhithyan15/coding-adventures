---
category: Repo policy / workflow reminders
---

# Sparse worktrees need their own enabled sparse-checkout setting before reapply

A newly created no-checkout worktree inherited a per-worktree setting disabling
sparse checkout. Enabling it in the shared repository config did not override
that setting, and reapply refused. After enabling the per-worktree setting,
reapply alone also left selected tracked paths absent because the index had
already been initialized from the base without populating files.

Initialize the index from the intended base, create the worktree's info
directory before writing its patterns, and use `git config --worktree` for
sparse settings. Populate the selected paths explicitly from that unchanged
index. Before editing or committing, assert both that `git write-tree` equals
the intended base tree and that the populated worktree has clean status.
Never interpret missing checked-out files as intended deletions.
