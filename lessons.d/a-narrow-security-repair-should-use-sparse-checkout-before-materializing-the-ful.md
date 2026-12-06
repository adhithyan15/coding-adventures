---
category: Repo policy / workflow reminders
---

# A narrow security repair should use sparse checkout before materializing the full repository

A full worktree checkout for a package-scoped Windows repair failed at 88% with `No space left on device`, because the repository tree is much larger than the worktree's free disk budget. Git cleaned the failed worktree path, but the attempt consumed time and left a branch ref to account for.

Before creating a worktree for a small package change, register it with `git worktree add --no-checkout`, set sparse checkout to the package, its direct local dependencies, the governing spec, and the relevant lessons, then materialize only those paths. If a full checkout fails, inspect `git worktree list`, the partial path, and disk usage before removing anything; preserve the commit and any source or test evidence.
