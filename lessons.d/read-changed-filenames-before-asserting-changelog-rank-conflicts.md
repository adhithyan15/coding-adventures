---
category: Repo policy / workflow reminders
---

# Read changed filenames before asserting changelog rank conflicts

A final review assumed a qualification shard used rank `00040`, then warned
that it would conflict with a waiting child. The actual changed-file list used
`00035`; the warning was wrong and no rename was needed. A pathspec naming the
assumed file had returned an empty diff, which was not evidence that its content
had been reviewed.

Copy exact paths from `git diff --name-only` or `git ls-tree` before reading
them or asserting rank conflicts. Read the newly added shard at the immutable
reviewed tree. Preserve the original review and publish a narrow correction to
its metadata; do not rewrite a reviewed or pushed branch for a nonexistent
conflict. The source/evidence review passed on the same tree and no child file
was renamed in this case.
