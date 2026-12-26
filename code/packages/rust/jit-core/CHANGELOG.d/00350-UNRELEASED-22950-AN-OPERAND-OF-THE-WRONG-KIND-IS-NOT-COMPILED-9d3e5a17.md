## Unreleased — #22950 — an operand of the wrong kind is not compiled

- Fix: CIR spells a `Str` and a `Var` the same way, so compiled code could
  read a register where the interpreter reads a string (`jmp_if_true Str("c")`,
  `cmp_eq x, Str("y")`), or a name where the interpreter finds none
  (`call_builtin Str("name")`, `trap Var("Trap.Bounds")`). `JITCore` now checks
  every operand against how vm-core's handler reads that position and refuses
  the function (`OperandKindMismatch { op, index }`, new). An op the table does
  not list takes no `Str`.
- Test: the backend on its own refuses a branch without a label name with
  `MalformedInstruction`, for `Str`, `Int` and `Bool` operands.
