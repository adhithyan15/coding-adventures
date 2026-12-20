---
category: Repo policy / workflow reminders
---

# Git file modes do not encode every checkout permission bit

The D21 current-main preservation proof compared an imported file's full Unix
permission mask with0644. Git correctly recorded100644, while the regular
non-executable merged checkout file had private0600 permissions. The assertion
failed before the remaining preservation/policy checks; no source was changed.

Git modes encode file type and executable status, not every read/write bit.
Compare the staged canonical mode with the intended Git tree, check regular
file type and executable status separately, and preserve existing permissions.
Do not chmod files merely to make an incorrect Git-mode proof pass. Rerun all
checks skipped by that failed premise and report physical permission guarantees
separately if a later execution/confinement contract actually requires them.
