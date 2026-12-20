---
category: Repo policy / workflow reminders
---

# Read build input dispatcher paths from the Git diff before opening them

A resumed read guessed that repository_inputs.go lived under internal/graphdiff.
The exact feature diff instead placed it at the Go build-tool root. The read
failed before implementation; no validation or source result followed from it.

Use the exact paths returned by git diff --name-only or rg --files before
opening a remembered basename. Keep reads bounded to the changed hunks when
the dispatch table is large, so a full-file dump cannot hide relevant output.
