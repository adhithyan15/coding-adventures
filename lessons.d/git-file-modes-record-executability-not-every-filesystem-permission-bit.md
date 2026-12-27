---
category: Repo policy / workflow reminders
---

# Git file modes record executability, not every filesystem permission bit

A Git tree's `100644` entry can legitimately materialize as a private `0600`
file under a restrictive umask. A preflight that compares all local permission
bits to `0644` rejects an unchanged checkout.

Validate file kind, the tracked owner-executable bit and complete blob bytes
against Git. Record actual filesystem permissions separately when before/after
identity requires them. Do not chmod source files to manufacture equality with
permission bits that Git never promised to preserve.
