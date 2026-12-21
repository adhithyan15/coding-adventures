---
category: Repo policy / workflow reminders
---

# Use the new worktree for every Git operation after creation

After creating a worktree from another directory, a chained `git merge` still
uses the original shell's repository and can advance its branch instead of the
new worktree. Separate worktree creation from later Git commands. For every
mutation, pass the new worktree's literal path to `git -C` and set the command's
working directory to that same path; check top-level, branch, and HEAD first.
