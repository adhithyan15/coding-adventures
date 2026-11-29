# Sparse worktree initialization on an overlay can exhaust inodes through whiteouts

- category: Repo policy / workflow reminders

A sparse worktree initialization in the lower layer of this overlay-backed workspace created whiteouts while materializing/removing tracked paths and exhausted the remaining inodes. Before creating or sparsifying a large worktree, check `df -i`; initialize it in the writable upper-layer location when possible, and stop if inode headroom drops sharply. File-size headroom does not prevent inode exhaustion. In this incident recovery required removing only regenerable cache data and relocating worktree initialization; do not delete user or source files to reclaim entries.
