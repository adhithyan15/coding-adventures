---
category: Repo policy / workflow reminders
---

# Cone-mode sparse checkouts include root files as well as selected directories

In cone mode, root-level tracked files belong to the selected cone alongside
the explicitly selected directories. After initializing a no-checkout
worktree's index with `git read-tree -mu HEAD`, a cone selecting `.github`
therefore materializes root files too. Expecting `.github` to be the sole
top-level entry is too strict; instead verify that no other top-level
directories were materialized. See
[`initialize-the-git-index-before-applying-a-sparse-checkout-to-a-no.md`](initialize-the-git-index-before-applying-a-sparse-checkout-to-a-no.md)
for initializing the empty index before assessing status.
