---
category: Testing & coverage
---

# Never run a test suite with GIT_DIR or GIT_WORK_TREE exported: its throwaway git init and commit hit the real repository

To run the CI-S15 scanner on a full export of a sparse worktree, `GIT_DIR` and `GIT_WORK_TREE`
were pointed at the real git directory. The scanner only reads, but its unit tests run in the same
shell did not: their `git init` wrote `core.worktree` into the shared `.git/config` (redirecting
every linked worktree to the scratch directory), and their `git add -A` and `git commit` put a
14,079-file deletion commit on the PR branch.

Do this instead: build a throwaway repository for the export (`git init` inside it, with no `GIT_*`
variables set), and never export `GIT_DIR` or `GIT_WORK_TREE` around anything that runs tests.
