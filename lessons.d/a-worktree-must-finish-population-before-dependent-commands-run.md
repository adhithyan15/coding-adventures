---
category: Repo policy / workflow reminders
---

# A worktree must finish population before dependent commands run

A status/read command was launched while a full worktree checkout still ran.
It saw transient staged deletions and untracked paths and produced a huge,
misleading status listing. A newly created no-checkout worktree was also used
before its sparse index and files were ready; the first merge failed during
checkout/stash handling. Neither state was a feature diff.

Await creation and sparse population, verify an expected source file exists,
and check clean status before merging or editing. Stop mutation scripts on the
first failed command so a later successful read cannot hide a failed merge.
Limit diagnostic output while checkout state is uncertain. Preserve any real
changes; never use a broad reset merely to make a status display disappear.
