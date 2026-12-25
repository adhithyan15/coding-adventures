## Unreleased — Floored binary `%` routing (#18496 item 2)

- **`%` Builtin.** `BuiltinCall("%", [lhs, rhs])` now routes directly to `__Sir.mod`
  in `emit_builtin_call`.


