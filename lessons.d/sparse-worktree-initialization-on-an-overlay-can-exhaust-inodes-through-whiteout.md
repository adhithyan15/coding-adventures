---
category: Repo policy / workflow reminders
---

# Sparse worktree initialization on an overlay can exhaust inodes through whiteouts

- category: Repo policy / workflow reminders

A sparse worktree initialization in the lower layer of this overlay-backed workspace created whiteouts; the subsequent attempt to set the sparse patterns failed with `ENOSPC`. File-size headroom did not prevent inode exhaustion. Recovery reclaimed 470 entries by deleting only two regenerable incremental-cache directories, then sparsified clean worktrees created in the writable upper layer using the exact CI path patterns. That freed about 628,000 inodes. Restoring the intended patterns afterward included source paths that the first pattern set omitted. Never remove `.git/index.lock` manually, and do not delete source or user data to reclaim entries; no source commits were lost in this incident.
