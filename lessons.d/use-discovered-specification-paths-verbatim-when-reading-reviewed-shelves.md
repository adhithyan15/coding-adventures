---
category: Repo policy / workflow reminders
---

# Use discovered specification paths verbatim when reading reviewed shelves

A warehouse preflight listed the exact path
`code/specs/D21j-exact-snapshot-context-registration.md`, then attempted to read
an abbreviated filename inferred from the feature title. Git correctly refused
the nonexistent path. No repository change or execution occurred, but the
avoidable lookup failure interrupted the source review.

Treat paths returned by a scoped tree or diff inventory as data. Carry the
exact discovered path into the next read instead of reconstructing it from the
work item's name. Verify the selected before/after identities before copying
any file from a reviewed shelf; a similarly named document is not a substitute.

The same preflight later guessed a capability-validator module while locating
the policy result fields. That module was absent; the independent policy scan
still completed and reported thirteen files with no findings. Use a scoped
file inventory before naming a helper too, and retain the distinction between
a failed lookup and a successfully completed independent check.
