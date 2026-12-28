---
category: Repo policy / workflow reminders
---

# Initialize a no-checkout worktree index before inspecting deletions

A newly created `git worktree add --no-checkout` can have an unpopulated index.
Configuring sparse patterns alone did not initialize it in this Git version;
`git status --short` then printed the whole repository as staged deletions.
No source was deleted, but the output obscured the actual state.

For a fresh, owned worktree only, set the narrow patterns and initialize its
index with `git read-tree -mu HEAD`. Verify `git diff --quiet HEAD` before editing
or inspecting status. This applies the sparse patterns without materializing the
large repository. Never use this reset-like initialization on an existing tree
with someone else's edits. Keep the primary checkout unchanged.
