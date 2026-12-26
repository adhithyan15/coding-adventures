---
category: Repo policy / workflow reminders
---

# Wait for worktree checkout completion before reading its status or package files

A large worktree creation yielded a running shell session. Reading its status before collecting completion reported transient mass deletions/untracked files and produced noisy output from an incomplete index. Wait for that exact creation session to finish successfully before any dependent status/read/edit, then check the clean tree. Do not interpret in-progress checkout state as damage or repair it with a reset.
