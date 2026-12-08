---
category: Repo policy / workflow reminders
---

# Verify the active worktree before editing

I began a D171 planner edit while the shell still targeted the primary checkout,
which another task was using for D168 integration. The 62-line change was
captured as a patch, checked to contain only my declarations, applied to the
intended D171 worktree, and the primary checkout's grammar file was restored
without touching its unrelated report or lesson changes.

Before editing a delegated work item, run `git rev-parse --show-toplevel`,
`git branch --show-current`, and `git status --short` with the intended absolute
worktree as the command working directory. Use that absolute path for every
write and build. If a path mistake happens, preserve and inspect the narrow
diff, apply it in the intended worktree, and restore only the specific
misplaced file after confirming it has no concurrent edits.
