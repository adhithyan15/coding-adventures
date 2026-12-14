---
category: Python
---

# Run Ruff on every changed Python file after the final test edit

An earlier green Ruff run can miss an import-order error introduced or retained
in the test file. After the last Python test or import edit, run the repository
Ruff command on every changed Python file, including tests, and inspect the
exact output before freezing the review head. Do not carry forward a lint result
from an earlier tree or a different Ruff configuration. Run it from the package
root: Ruff's default import classification can differ when the same file is
linted from the workspace root. Record the Ruff version, working directory,
command, and config origin with the result.
