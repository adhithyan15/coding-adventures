---
category: Repo policy / workflow reminders
---

# Compare a private Git index against its intended parent rather than the active HEAD

A D168 spec-only commit was being assembled with `GIT_INDEX_FILE` after
`git read-tree origin/main`, while the active checkout contained the later B2
work. Running `git diff --cached --check` compared that private index with the
active checkout's `HEAD`, so unrelated reverse differences entered the check.

Pass the intended parent explicitly: `git diff --cached --check "$task_base"`.
Use the same parent for `commit-tree`, inspect the resulting changed-file list,
and keep the active checkout's index untouched. A private index changes the
staging area; it does not change the default comparison revision.
