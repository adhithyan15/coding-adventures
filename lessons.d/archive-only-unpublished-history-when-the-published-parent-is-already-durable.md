---
category: Repo policy / workflow reminders
---

# Archive only unpublished history when the published parent is already durable

An archival bundle of a short unpublished documentation branch accidentally
included all reachable repository history. The command was stopped before
completion; no remote write occurred. A replacement bundle excluded the exact
already-published parent and preserved the two unpublished commits in 21 KB.

Pin the original tip with an archive ref first. Create an incremental bundle
with that ref and `^<verified-published-parent>`, then run `git bundle verify`.
Record that the bundle requires the published parent; it is not a standalone
repository backup. Avoid wasting disk and CPU while other builds are running.
