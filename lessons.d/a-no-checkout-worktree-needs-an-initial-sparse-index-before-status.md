---
category: Repo policy / workflow reminders
---

# A no-checkout worktree needs an initial sparse index before status

`git worktree add --no-checkout` can leave an empty index. Configuring sparse
patterns alone then leaves the working directory empty and status describes
every tracked file as deleted. That is incomplete setup, not evidence of a
source deletion or a failing test. Do not print that enormous status listing.

Before editing, measure the exact sparse closure in Git objects, configure
its anchored patterns and initialize the new empty index with
`git read-tree -mu HEAD`. Verify the index tree equals HEAD, the selected
physical bytes match tracked blobs and status is clean. Use this only for
the new unedited worktree; never apply it to an existing worker's changes.
New files outside exact sparse patterns also require explicit pattern
expansion or a scoped `git add --sparse`; a failed add is not a commit.
Capture the committed test SHA before preserving a RED qualification.
