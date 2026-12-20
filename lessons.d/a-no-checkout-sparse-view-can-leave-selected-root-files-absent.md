---
category: Repo policy / workflow reminders
---

# A no-checkout sparse view can leave selected root files absent

A sparse worktree index can list selected files that are not physically present
in the working tree. `git read-tree` may initialize the index without checking
out all selected root guidance files, even when the index and sparse rules look
correct.

Before editing in a fresh sparse view, check that every selected tracked input
is present on disk as well as in the index. Restore only a known selected file
that is absent, from the intended `HEAD`, before making edits. Never overwrite
an existing file or uncommitted user work. After editing, inspect the full
staged path set and reject unexpected deletions.
