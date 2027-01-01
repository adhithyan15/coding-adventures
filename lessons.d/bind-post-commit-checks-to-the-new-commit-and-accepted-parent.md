---
category: Testing & coverage
---

# Bind post-commit checks to the new commit and accepted parent

Use different guards before and after a commit. Before committing, require the
accepted parent HEAD and the exact expected index tree. Afterward, verify the
actual new commit's parents and tree, the clean worktree, and every adopted
source input. Requiring the old parent as the post-commit HEAD rejects a valid
commit before checking its result.

Preserve a failed checker and its stage. Correct the checker in a new version,
then inspect the existing commit. Do not repeat the commit operation merely
because a post-commit assertion used the pre-commit condition.
