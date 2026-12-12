---
category: Python
---

# Use itertools pairwise for adjacent index checks under Ruff

The new bounded source-map receiver used zip(values, values[1:]) to check
adjacent ordered indices. Ruff RUF007 rejected that form before tests ran.
Use the standard-library itertools.pairwise helper, as the existing MIR
receiver already does. Run focused lint before broader suites; fix the
reviewed operation directly rather than enabling blanket unsafe auto-fixes.
