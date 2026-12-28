---
category: Repo policy / workflow reminders
---

# Secret scans must use the verified full commit identifier

A warehouse scan was invoked with an incorrect abbreviated checkpoint instead
of the commit just reported by Git. The scanner failed to resolve it and exited
2, so it provided no scan result. No push followed that failed scan.

Read the full 40-character identifier from `git rev-parse HEAD` or the completed
commit command and bind the scan and push to that exact object. Treat exit 2 as
an inspection failure, never as a clean scan. Resolve the identifier, rerun the
scan, verify exit 0, then push the same immutable object.

A later recurrence manually expanded a short hash into an incorrect full hash.
Avoid hand transcription entirely: assign `checkpoint=$(git rev-parse HEAD)`,
scan that variable, and push the same variable only after successful exit.
A syntactically full hash is insufficient unless Git resolved the object.
