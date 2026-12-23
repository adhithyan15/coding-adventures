---
category: Repo policy / workflow reminders
---

# A repository ignore pattern can silently drop a source file from a commit: build the committed tree, not the worktree

The first `safex-lang` commit had no `src/compile.rs`: the root `.gitignore`
has `compile.*`, so `git add <directory>` skipped it, `git status` showed
nothing, and every gate passed in the worktree where the file existed. A
restore with `git checkout -- src` then left half-edited text in it. Before
committing a new package run `git status --ignored <dir>` and read the `!!`
lines, and run the gates once on a `git archive` of the commit.
