---
category: Repo policy / workflow reminders
---

# A fresh fetch can change the planned base before a specification is committed

A reader-policy composition fetched and merged current main as required, then
asserted it still matched the base recorded during its overlap audit. Main had
advanced with two unrelated TypeScript test/changelog paths, so the assertion
correctly stopped before any specification or component merge was performed.

Read the actual merged base after the fresh fetch; inspect incoming paths and
carry their exact blobs/modes into the preservation proof and specification.
Do not undo the successful main update, pretend the stale base was tested or
continue downstream using a failed orchestration result. New main changes
require a conscious scope check, not a frozen expectation that main stood still.
