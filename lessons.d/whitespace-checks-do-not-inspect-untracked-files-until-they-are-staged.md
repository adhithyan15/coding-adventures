---
category: Repo policy / workflow reminders
---

# Whitespace checks do not inspect untracked files until they are staged

The first warehouse validation ran `git diff --check` while a new lesson was
untracked. It reported no problem, but `git diff --cached --check` found a
trailing blank line once the new files were staged. The unstaged check never
examined that file.

Normalize new text files to one final newline, stage only the intended owned
paths, then run `git diff --cached --check` before committing. Inspect both
tracked changes and newly added files when reporting a clean patch. This does
not justify staging other agents' unfinished changes in a shared checkout.
