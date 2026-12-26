# A merge must target the newly created worktree explicitly

When several linked worktrees share one repository, a shell's current directory can still point to the previous branch after creating another worktree. A merge run there changes the wrong branch even though the intended worktree exists.

Use `git -C <worktree> merge ...` for the merge, then check that worktree's branch, parents, and status before continuing. If a merge lands on an unpublished local branch by mistake, preserve its commit under a recovery ref before restoring the branch; never rewrite a shared or published branch.

category: Repo policy / workflow reminders
