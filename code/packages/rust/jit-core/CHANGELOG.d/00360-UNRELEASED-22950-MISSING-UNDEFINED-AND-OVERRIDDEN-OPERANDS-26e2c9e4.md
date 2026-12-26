## Unreleased — #22950 — missing, undefined and overridden operands stay interpreted

- Fix: `JITCore` compiled several functions the interpreter fails or runs
  differently. It now refuses them with new `RefusalReason` variants:
  too few or too many operands (`OperandCountMismatch { op, expected, got }`),
  a variable read where it may not have been written
  (`MayReadUndefined { name }`), a `call_builtin` the specialiser would rewrite
  into a typed op (`BuiltinLoweringMismatch { name }`), and an op the VM has a
  registered handler for (`LanguageOpcode { op }`), which also withdraws code
  compiled before the handler was registered.
  An op the interpreter has no handler for is `UnsupportedOp`, whatever the
  backend thinks of it. `trap` and `global_*` take a `Str` name only, not raw
  bytes.
