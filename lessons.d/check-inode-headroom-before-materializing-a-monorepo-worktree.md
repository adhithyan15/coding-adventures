---
category: Repo policy / workflow reminders
---

# Check inode headroom before materializing a monorepo worktree

A full additional checkout tried to materialize 418,663 tracked files while
the workspace had only about 202,636 free inodes. It failed partway with No
space left on device despite 6.1 GiB of available byte capacity. Git rolled
back that new checkout automatically: its directory and worktree registration
were absent afterward, and byte/inode headroom returned. No edits, unique
commits, existing worktrees, caches or evidence were removed.

Check both byte capacity and free inodes before a large checkout. Measure the
actual source/test/metadata/doc closure first. For a newly owned no-checkout
worktree, use private sparse settings, verify effective configuration and
anchored patterns, initialize its index explicitly, and monitor an inode
reserve during materialization. Verify physical modes/blobs, index identity
and clean status before edits. Do not retry a full checkout, guess cleanup
paths, or interpret setup failure as a source-test result.
