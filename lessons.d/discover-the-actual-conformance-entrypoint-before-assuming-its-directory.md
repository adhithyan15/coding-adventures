---
category: Repo policy / workflow reminders
---

# Discover the actual conformance entrypoint before assuming its directory

Read-only preparation for the next build-input task guessed that two conformance
runner files lived directly under code/scripts. They did not exist there; rg
reported errors and only the independently valid Go-source search completed.
No source mutation, build or conformance result followed from that failed read.

Use rg --files with exact basename filters, then inspect returned paths. A
remembered test filename or summary is not evidence of its directory, and a
mixed search with one valid target is not a complete scan. Keep the read-only
failure distinct from CI or implementation failures and do not repeat guessed
locations in a dependent command.
