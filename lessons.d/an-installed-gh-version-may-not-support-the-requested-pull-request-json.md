---
category: Repo policy / workflow reminders
---

# An installed gh version may not support the requested pull request JSON field

- category: Repo policy / workflow reminders

Check `gh <command> --help` or its accepted fields before scripting `--json` output. In the installed GitHub CLI version, `gh pr checks --json` is unsupported; a script that assumes it exists fails before producing data. Prefer a supported `--json` field list or parse the command's documented plain output with explicit failure handling.
