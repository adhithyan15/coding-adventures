---
category: Repo policy / workflow reminders
---

# Discover stored shelf paths before opening a design from its branch name

Read-only backlog preparation guessed D21o-closed-esm-assembly.md from its
branch label. The stored specification was actually named
D21o-closed-snapshot-esm-assembly.md. Git refused the nonexistent path; no
source read, build result or next-item implementation followed from that call.

Use the exact paths returned by git diff --name-only or git ls-tree for the
reviewed shelf before opening its specification. Branch labels are not file
identities, even when the general subject is remembered correctly.
