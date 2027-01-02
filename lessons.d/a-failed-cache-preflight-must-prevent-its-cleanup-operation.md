---
category: Repo policy / workflow reminders
---

# A failed cache preflight must prevent its cleanup operation

A descriptor scan raised a permission error, but a following shell command
still removed a finished task-owned Go cache. Source and log readbacks survived;
that epoch's newly generated fuzz corpus had not been copied and verified, so
its preservation remained unknown. A later successful run does not repair
missing evidence from the earlier attempt.

Keep validation and deletion in one fail-closed operation. Bind the exact owned
cache directory and parent, verify producer completion, preserve and read back
source, logs, archives, retained binaries and new fuzz inputs outside the cache,
and stop before deletion when a required check fails. Use a pinned directory
handle and symlink-safe deletion rather than a later path-only shell removal.
Record planned, attempted and completed actions separately.

Classify process effective UIDs from process status. State the descriptor scope
that was actually observed; an inaccessible privileged process is not proof of
zero open descriptors everywhere. Preserve failed preflights and use a fresh,
readback-verified report before the exact authorized cleanup attempt.
