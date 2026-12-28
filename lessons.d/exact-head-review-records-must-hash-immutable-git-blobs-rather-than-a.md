---
category: Repo policy / workflow reminders
---

# Exact-head review records must hash immutable Git blobs rather than a concurrently edited worktree

A review can be bound to a committed head while a worker has already begun the next test edit. Hashing the current path then records a different file under the reviewed head. Read the complete blob with `git show <reviewed-head>:<path>` and hash those bytes. Keep mutable worktree observations separately labelled. If a record mixed the two, preserve it and add a correction with the exact committed hashes; do not silently rewrite the historical record.
