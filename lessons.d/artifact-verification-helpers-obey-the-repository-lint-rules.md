---
category: Python
---

# Artifact verification helpers obey the repository lint rules

A small pure-Python coverage reconciliation helper passed its numerical checks
but Ruff rejected its standard-library import ordering. Correcting the import
order made it conform without changing the calculation.

Evidence-directory helpers are still code. Run the repository's normal lint
check before freezing their hashes; a correct numerical result does not imply
the helper passes formatting or import policy.
