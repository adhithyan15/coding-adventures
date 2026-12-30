---
category: Testing & coverage
---

# Python TAP test identifiers must be stable tokens

A Python `coding_adventures_test_bootstrap` suite bailed out during registration
when descriptive sentences with spaces were supplied as test identifiers. The
failure occurred before the tests ran.

Use stable lowercase tokens such as `fit-matrix` for `Suite.add` and put longer
descriptions in docstrings. Verify the planned TAP cases complete, including on
a newly registered test suite.
