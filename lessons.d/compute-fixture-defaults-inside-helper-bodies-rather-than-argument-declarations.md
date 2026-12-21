---
category: Python
---

# Compute fixture defaults inside helper bodies rather than argument declarations

A compressed-format fixture used a computed content length as a helper's
default argument. Ruff B008 rejected that call in the declaration before the
test run. Use a None sentinel and compute the default from the helper's owned
immutable content inside its body. Run Ruff immediately after adding tests so
this fixture-only correction happens before expensive validation.
