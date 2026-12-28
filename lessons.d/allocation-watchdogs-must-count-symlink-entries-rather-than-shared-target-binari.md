---
category: Repo policy / workflow reminders
---

# Allocation watchdogs must count symlink entries rather than shared target binaries

A resource watchdog for a clean Linux BUILD followed three Python symlinks with stat(), counting one shared 30.9 MB interpreter three times. It reported 128.3 MB for a venv whose lstat()-measured entries occupied 35.7 MB and stopped only its own process. Preserve this run as INVALID_SETUP, not a product failure or pass. Count lstat() entries, measure index and index.lock separately, keep the free-byte/inode floors, and rerun only after correcting the accounting. Shared target binaries already present outside the worktree are not new worktree allocations.
