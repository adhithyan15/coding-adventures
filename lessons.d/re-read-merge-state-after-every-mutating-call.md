---
category: Repo policy / workflow reminders
---

# Re-read merge state after every mutating call

A normal merge command left an unresolved merge state, but a later handoff
reused an earlier clean-tree observation and incorrectly said no merge had
occurred. The merge had in fact set `MERGE_HEAD` and populated the index with
the expected staged merge result and six unmerged paths.

After every Git mutation, immediately inspect the actual `HEAD`, branch,
`MERGE_HEAD`, worktree status, and unmerged path list from the target worktree
before describing its state or making a dependent change. A failed or partial
multi-step command does not roll back earlier successful mutations, and
previous status output is not current evidence.
