---
category: Repo policy / workflow reminders
---

# A positive non-cone sparse parent pattern can materialize the entire subtree

While preparing a small PR worktree, I included a positive `/code/` pattern
after an exclusion. In non-cone sparse-checkout syntax, that re-included the
whole `code` subtree; checkout filled the remaining disk before it reached the
requested files. The worktree was new and had no source edits, so I removed
only that incomplete checkout and retained its branch ref at the requested
commit.

Use exact file patterns and verify the sparse list plus `git ls-files -t` flags
before checkout. After a no-checkout worktree, restore its full index before
using skip-worktree state, and confirm only the intended files are materialized
and status is clean. Check disk usage before checkout instead of assuming a
positive ancestor pattern selects only the named directory entry.
