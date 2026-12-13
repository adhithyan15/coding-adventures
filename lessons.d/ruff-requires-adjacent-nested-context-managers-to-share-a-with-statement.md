---
category: Python
---

# Ruff requires adjacent nested context managers to share a with statement

The first closed fixture-refusal test nested an `assertRaises` directly inside
`patch.object`. Ruff SIM117 rejected the redundant nesting. Put both context
managers in the same `with` statement, retaining the exception binding and
the patch lifetime. Run Ruff before expensive full-suite/native validation.
