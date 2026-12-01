---
category: Rust
---

# Keep repository scripts and Cargo commands in their distinct working directories

A Python source edit addressed `code/packages/rust/...` while the command's
working directory was already `code/packages/rust`, so it failed before editing
or staging anything. This monorepo has separate roots: run repository helpers
from the checkout root and Cargo commands from `code/packages/rust`.

Use separate commands with explicit working directories when a task needs both.
Do not continue to Cargo validation after a preceding edit script fails; chain
operations with `&&` or enable shell `set -e` so failed edits stop the command.
