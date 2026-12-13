---
category: Repo policy / workflow reminders
---

# Run committed-diff whitespace checks against an explicit base

A clean-tree `git diff --check` only compares the working tree with the index;
it cannot detect whitespace already committed on the branch. Before reporting a
branch check as clean, run `git diff <base>...<exact-head> --check` after the
relevant changes are committed, and record both revisions. Use the ordinary
working-tree or cached diff checks for edits that are not committed yet.
