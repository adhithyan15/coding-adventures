---
category: Repo policy / workflow reminders
---

# A preserved shared checkout is not an inventory of current main

A read-only investigation searched the user’s preserved root checkout for modules present only on current main, then guessed a standalone archive implementation filename. The root intentionally stays at its owner’s revision, and archive inspection actually lives in `release_gate.py`. Discover paths and definitions with `git ls-tree`/`git show` at the pinned target revision, or use the task’s own main-based worktree. Preserve shared checkouts instead of updating them to fix a search.
