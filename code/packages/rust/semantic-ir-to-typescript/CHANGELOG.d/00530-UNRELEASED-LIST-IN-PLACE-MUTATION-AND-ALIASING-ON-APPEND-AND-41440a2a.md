## Unreleased — List in-place mutation and aliasing on append and += (#18496 item 4)

- **In-place addition `+=`.** `BuiltinCall("+=", [lhs, rhs])` now routes to `__Sir.iadd` in `emit_builtin_call`.

