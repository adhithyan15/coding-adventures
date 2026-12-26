---
category: Repo policy / workflow reminders
---

# Wait for worktree checkout completion before reading its status or package files

A large worktree creation yielded a running shell session. Reading its status before collecting completion reported transient mass deletions/untracked files and produced noisy output from an incomplete index. Wait for that exact creation session to finish successfully before any dependent status/read/edit, then check the clean tree. Do not interpret in-progress checkout state as damage or repair it with a reset.

The same race can affect a merge: during a medical CI repair, a merge was
started before the checkout session completed. Git refused its attempted
autostash with index.lock held by checkout. Await the checkout exit first;
then retry the ordinary merge. Never remove the live lock or reset the tree.
