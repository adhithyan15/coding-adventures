---
category: Repo policy / workflow reminders
---

# Changelog integration must inspect prepend versus append before preserving prose

A fresh-main integration correctly asserted that copied prose must preserve the
current main text, but assumed every historical prose change was an append.
The package changelog instead inserted a bullet under its existing version
heading. The assertion stopped before any prose was written.

Inspect each exact diff and apply its bounded hunk to the current file. Keep
append-only handling for files whose original delta actually is an append;
never replace a current changelog wholesale to work around an assertion.
