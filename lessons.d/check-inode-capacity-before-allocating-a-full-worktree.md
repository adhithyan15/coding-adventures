---
category: Repo policy / workflow reminders
---

# Check inode capacity before allocating a full worktree

On the shared overlay, free bytes and free inodes are different budgets. A
full `git worktree add` was attempted with about 19 GB free, but the checkout
failed at 79% because only 331,962 inodes remained for roughly 411,940 tracked
paths. This is a checkout setup failure, not a test result.

Before creating a full worktree, inspect both `df -B1` and `df -i`, and estimate
the tracked path count with `git ls-tree -r --name-only <sha> <paths> | wc -l`.
Keep at least 100,000 free inodes and 2 GiB free bytes for other work. If the
full path count exceeds the available budget, use `git worktree add
--no-checkout` followed by explicit sparse-checkout patterns for the package,
its BUILD dependency closure, and required specs/lessons. Initialize the sparse
index only after confirming the selected path count fits the reserve.

If worktree creation fails, inspect `git worktree list`, the branch ref, and
the target path before cleanup. A branch may have been created even though no
worktree was registered. Preserve existing worktrees and refs; do not remove
another task's checkout to make room.
