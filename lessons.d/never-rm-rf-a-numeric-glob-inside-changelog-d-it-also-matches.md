---
category: Repo policy / workflow reminders
---

# Never rm -rf a numeric glob inside CHANGELOG.d, it also matches tracked shards

While resolving a merge, `rm -rf CHANGELOG.d/001[2-6]0-*` was meant to remove the
shards the other branch had added. Shard ranks are not unique to a branch, so the
glob also deleted a security shard that `main` already tracked. It showed only as
an unstaged ` D` in `git status`, easy to miss among merge output.

Remove merged-in files by name, from the list git gives (`git diff --name-only
--diff-filter=A HEAD MERGE_HEAD`), with `git rm`. After any bulk removal, check
`git status --short | grep "^.D"` before committing.
