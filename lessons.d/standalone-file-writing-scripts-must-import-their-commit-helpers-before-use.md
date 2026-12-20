---
category: Repo policy / workflow reminders
---

# Standalone file-writing scripts must import their commit helpers before use

The D21h spec-writing script completed its file write, then raised NameError
because it used subprocess for the subsequent Git steps without importing it.
No add or commit ran, and the spec remained an untracked owned file. The failed
command was not treated as a successful spec-first commit.

Import every helper in each standalone script, collect its actual exit status,
and inspect status before recovery. Preserve the successfully written owned
file, validate it, then explicitly add/commit it and verify the returned head.
Do not assume later steps ran merely because the file-writing stage succeeded.
