## Unreleased — #18470 re-review — a builtin sees a boolean as a `Bool`

- `CALL_BUILTIN` passed every argument register as `Value::Int`, so a boolean
  reached the builtin as 0 / 1. The interpreter tier passes the `Bool` a
  comparison produced, so a function such as `(b : bool) -> bool` calling
  `(equal? b 0)` answered `#f` interpreted and `#t` once compiled. A call with
  a boolean argument now encodes as the new `CALL_BUILTIN_KINDS` (opcode
  `0x65`): each argument carries a kind byte, `0` for `Int` and `1` for
  `Bool`. A register counts as boolean when it is a `bool` parameter or every
  write to it is a comparison, a `const_bool` or typed `bool`; a `bool`
  literal argument is a `Bool` too. A call with no boolean argument keeps the
  old encoding, byte for byte. An unknown kind byte or a truncated argument
  list fails closed. Test: `a_boolean_register_reaches_a_builtin_as_a_bool`.
  Every `lang_matrix` Vm and Jit cell (2,084) and the other frontends' JIT
  tests pass unchanged.

