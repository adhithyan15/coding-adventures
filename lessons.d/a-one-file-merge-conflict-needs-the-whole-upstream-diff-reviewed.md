---
category: Repo policy / workflow reminders
---

# A one-file merge conflict still requires reviewing that whole file against both parents

When a merge reports one conflicted file, resolving the conflict markers by
choosing one stage can discard the other branch's nonconflicting edits in that
same file. That happened in `repository_inputs.go`: choosing the PR stage kept
its Cargo config hash input but lost main's Java protocol selector and related
input declarations, leaving a compile error.

After resolving a conflicted file, compare the complete result with both
parents. For an integration change, compare against the merge base's upstream
head and verify that the diff contains only the intended branch additions plus
the union of both sides' independent behavior. Run the affected package's
build or tests before handing off.
