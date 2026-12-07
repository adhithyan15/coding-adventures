---
category: Supply chain & CI pinning
---

# A tracked executable is still a regular source blob

A source-admission check initially required the checked-in supervisor to have
Git mode `100644`. The repository tracks that script as `100755`, so the check
refused before reading or executing the pinned blob. The mode is executable,
but the tree entry is still an ordinary regular-file blob.

Accept the explicit regular Git blob modes `100644` and `100755`, and record
the exact admitted mode. Continue rejecting symlink mode `120000`, submodule
mode `160000`, and every unknown mode or object type. Add controls for both
accepted modes and each rejected mode so the source boundary stays precise.
