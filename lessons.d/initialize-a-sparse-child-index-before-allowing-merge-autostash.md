---
category: Repo policy / workflow reminders
---

# Initialize a sparse child index before allowing merge autostash

The initial no-checkout Rosie CPU child had an incomplete sparse index when a
main merge began. With merge autostash enabled, Git treated missing checkout
content as changes, attempted to restore a huge temporary patch and refused.
No source had been edited, and the final tree was clean at the intended parent.

Wait for sparse materialization, verify `git write-tree` equals `HEAD^{tree}`
and status is clean before merging. For a newly initialized, unedited child,
disable merge autostash for that merge command. Do not apply this to an
existing worker's source changes or reset another worktree to repair setup.
