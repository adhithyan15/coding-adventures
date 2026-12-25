---
category: Repo policy / workflow reminders
---

# A yielded prerequisite command must finish before staging its outputs

A preservation proof compared incoming Git entries and then wrote the new spec.
The command yielded a live session after ten seconds. The caller immediately
attempted to stage and commit the spec before the writer completed, so both
commands failed harmlessly with no commit. The source proof later completed.

A returned session ID means the prerequisite is still running, even when the
next operation is only a Git add. Poll that exact session to its terminal exit,
verify success and the expected output, and only then stage or consume it.
Batch independent reads; serialize dependent writes and commits. For large
identity proofs, compare parsed tree maps instead of launching Git per path.
