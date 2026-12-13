---
category: Repo policy / workflow reminders
---

# Budget worktree checkouts by allocated bytes, not logical file size

A source-only Git worktree checkout looked like roughly 399 MB by logical
file sizes but consumed about 511 MB of allocated disk blocks. The extra
allocation came from filesystem block and per-file overhead across a large
checkout. Before creating a worktree under a tight shared reserve, estimate
or measure allocated bytes (for example, `du -s -B1`) and include file-count
overhead. When source preparation needs only a narrow view, use a reviewed
sparse checkout that keeps the needed specs, package sources, tests, and repo
instructions; the full tracked tree remains recoverable from the unchanged Git
commit.
