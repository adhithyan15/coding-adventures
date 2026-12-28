---
category: Repo policy / workflow reminders
---

# Run a scoped source write from its declared directory and fail on missing paths

A Part-stream package command used repository-relative output paths while its
working directory was already the package. Both writes failed, then existing
six tests passed because a chained shell returned only its final command's
status. No new adapter qualification was claimed, but the output could mislead.

Use the declared repository root or absolute paths for source mutations, and
stop the shell on failed writes. Run tests in a separate explicit package scope
and verify discovery includes the added tests. A successful old suite is not
proof a new file exists or was exercised. The corrected slice runs13 tests.
