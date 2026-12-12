---
category: Repo policy / workflow reminders
---

# A checkout can exhaust inodes while bytes remain

A Git worktree can fail while materializing many tracked files even when the
filesystem has ample free bytes. Check inode capacity as well as byte capacity
before adding a full worktree. For a large repository, create it with
`git worktree add --no-checkout`, configure cone-mode sparse paths for the task,
then populate only those paths. Keep the primary checkout intact.

Verify `git rev-parse --show-toplevel` and `git status --short --branch` before
any mutation. A missing or failed worktree path can leave a shell in the shared
main checkout, so never infer the active repository from the requested
`workdir` alone.
