---
category: Repo policy / workflow reminders
---

# Anchor new worktree paths at the repository root when running commands inside a worktree

`git worktree add .codex/worktrees/<name>` resolves the destination against the
current command directory. Running it from an existing
`.codex/worktrees/<branch>` therefore created a nested worktree inside that
branch instead of a sibling. The no-checkout tree had not been populated, so no
source was lost, but its path was wrong for the planned sparse audit.

**Fix:** move the no-checkout worktree to the intended sibling path with
`git worktree move`, then configure sparse checkout and verify the result with
`git worktree list --porcelain` from the target tree.

**Do differently:** use an absolute destination when creating a worktree from
inside another worktree. Do not infer its final location from the repository
root; Git resolves relative destinations from the current command directory.
