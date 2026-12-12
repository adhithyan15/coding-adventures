---
category: Testing & coverage
---

# Validation paths must match each command working directory

A mixed verification batch launched repository-relative Ruff and lesson paths
from the Rust workspace directory. Both checks failed before reading their
inputs, while the correctly located Cargo command still ran. A final command's
success would not turn those earlier setup errors into passing checks.

Run repository validators from the repository root and Cargo from its declared
workspace, or use explicit absolute paths. Inspect every result, correct setup
failures, and retain the actual successful replay. Keep those failures separate
from semantic regression reds and from the independently executed Cargo result.
