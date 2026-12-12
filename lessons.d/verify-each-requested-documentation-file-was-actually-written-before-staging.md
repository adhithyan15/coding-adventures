---
category: Repo policy / workflow reminders
---

# Verify each requested documentation file was actually written before staging

A script updated the in-memory README string, then reassigned its path variable
for the changelog without writing the README. The changelog and specs committed,
but the README changes were absent from both the commit and status. Before
committing a multi-file documentation pass, inspect `git diff --stat` and read
each requested file from disk; only successful `write_text` calls change the
working tree.
