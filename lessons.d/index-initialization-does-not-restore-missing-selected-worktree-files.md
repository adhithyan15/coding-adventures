---
category: Repo policy / workflow reminders
---

# Index initialization does not restore missing selected worktree files

During recovery of an interrupted new checkout, loading HEAD into the index
and running read-tree again returned zero but left 12,858 selected files
absent. The index already described those paths, so a successful metadata
operation was not evidence that their working-tree bytes had been restored.

Retain every interrupted byte and verify observed files against the remote-
retained baseline before recovery. After native sparse-rule membership matches
the measured set, enumerate missing selected paths explicitly. Restore just
those original paths from HEAD with literal NUL-delimited pathspecs, keeping
existing files untouched. Recheck every physical mode/blob, the complete set,
index-tree identity, clean status and resource headroom. Preserve the zero-exit
but incomplete observation instead of counting it as a successful setup.
