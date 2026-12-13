---
category: Testing & coverage
---

# Rebuild ignored package outputs after switching worktree branches

After reusing the diagram worktree on a different branch, the tracked sources
were correct but ignored TypeScript `dist/` outputs still reflected the earlier
CPU-cycle implementation. The Products two-clean-build check then produced two
different diagram asset names. Rebuilding only `diagram-layout-graph` did not
clear the mismatch; rebuilding the full declared diagram dependency chain from
the checked-out sources made the same reproducibility check pass.

`git switch` preserves ignored files. When changing branches in a reused
worktree, inspect generated outputs consumed by the next build and run the
consumer's declared leaf-to-root build closure before trusting its output. Keep
the first result as a diagnostic, not a pass, until the exact current-source
closure has been rebuilt and the same reproducibility oracle passes.
