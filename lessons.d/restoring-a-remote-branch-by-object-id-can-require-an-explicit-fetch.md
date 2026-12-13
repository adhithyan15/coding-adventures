---
category: Repo policy / workflow reminders
---

# Restoring a remote branch by object ID can require an explicit fetch before local verification

After PR21246's squash merge auto-deleted its remote branch, restoring the
reviewed head with an object-ID push succeeded but did not create the local
origin tracking ref under this checkout's narrow fetch configuration. Cleanup
correctly stopped at its remote-preservation assertion before removing files.
Explicitly fetch the restored branch into its matching remote-tracking ref,
verify the exact object and clean worktree, then remove/prune normally.

Squash ancestry can still make safe branch deletion refuse. Keep that tiny
local branch and its preserved remote rather than forcing deletion; the large
worktree is already gone and no commits need to be risked for tidiness.
