## Unreleased — #22950 — a compiled callee is checked on every call

- Fix: a JIT handler declines a call whose arguments are not of the declared
  kinds (`work(x: i64)` given `true` failed where the interpreter returned
  `Bool(true)`), whose callee is not the function compiled, made under a limit
  or mode set since compiling, or that would write `Null` over a destination an
  interpreted `ret_void` leaves alone. The interpreter runs it.
- Fix: the compiled entry runs only for a module that defines it; `execute`
  answered for a missing function from another module's code.
- Handlers that `VMCore::register_opcode` removes are registered again on the
  next run, for code that does not use the new op.
- Tests: `reads()` is checked against vm-core's `STANDARD_OPCODES`; loop and
  back-edge `MayReadUndefined` cases; the `RegisterLimit` bound of that check.
