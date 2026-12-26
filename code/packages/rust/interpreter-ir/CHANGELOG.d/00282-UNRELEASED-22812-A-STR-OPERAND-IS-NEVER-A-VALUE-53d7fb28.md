## Unreleased — #22812 — a `Str` operand is never a value

- **`verify` refuses a `Str` in a value slot** (V13, `WrongOperandKind`). `vm-core` reads it as a string, the CIR lift as a register, so `ret Str("x")` passed with no `x` anywhere. This covers the registry `str` operand kind and the arguments of `call` and unregistered builtins. Make strings with `str_const`. LANG107 §2.4 is amended.
- **Global names are `Str` only and `cast`/`type_assert` type names are `Var` only**, the forms `vm-core` reads.
- **The V22 budget is module-wide** (`MAX_MODULE_FLOW_WORK`, `LimitId::ModuleFlowAnalysis`), and its cost now includes set copies, exception edges and name lookups.
- **`LimitExceeded` prints large values unsigned**; only a register index prints as negative.

