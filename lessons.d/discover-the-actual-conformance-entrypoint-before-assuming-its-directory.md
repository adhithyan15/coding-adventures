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

The same rule covers generated lesson shards: a guessed filename glob missed
the tool's truncated filename and stopped a read-only follow-up. Use the exact
returned path, then rerun the inspections that never executed.

During D21h's independent design review, a truncated diff-stat filename was
mistaken for the full lesson path. Its missing-file read prevented the chained
remaining contract reads from running. Discover exact changed names with
`git diff --name-only` before opening them, and rerun every skipped inspection;
a failed first read is not evidence that later chained reads completed.

D21j follow-up research guessed `D21d-snapshot-read-types.md` although the
tracked specification is `D21d-snapshot-read-type-artifacts.md`. The read-only
command exited2; no edit or validation depended on that missing read. Discover
the actual tracked spec path before opening it, even when its identifier is
known. Repeat the intended contract read using the returned complete name.

D21l preparation then guessed a boundary JSON location and a Go buildinputs
glob from conceptual names; both were nonexistent and the read exited2. No
mutation or validation depended on it. A full tracked-path inventory found the
actual fixture boundary and D21e contract, which were then read successfully.
Treat the full path inventory as the prerequisite for every follow-up operand,
including paths whose subsystem or display name is already familiar.

During D21m review, a batched read used a guessed boundary_history test name
after the changed-path inventory had already listed boundary_narratives. The
missing-file read exited1 after source/stat inspection, with no mutation or
test run. Use the exact discovered test filename for the remaining review;
a familiar descriptive synonym is not an executable path.
