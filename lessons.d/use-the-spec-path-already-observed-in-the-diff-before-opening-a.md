---
category: Repo policy / workflow reminders
---

# Use the spec path already observed in the diff before opening a review file

During the raw-reference delivery review, the diff listed the exact spec path,
but a later read guessed a different filename and failed. Reuse the observed
path before issuing a read. If discovery is needed, use `rg --files` and read
the returned filename rather than reconstructing one from the feature name.

The first attempt to record this lesson also guessed the category `workflow`,
which the lesson tool rejected without creating a file. Read `lessons.d/_meta.md`
and use its exact category names; this lesson uses the listed repo policy
category. A failed inspection is not a completed review check.
