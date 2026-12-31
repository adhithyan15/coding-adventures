## [0.7.0] — 2026-10-19 (LANG83 PR1b — floor division, `trap`, `write_i64`)

- **`GenericCirJit` compiles the LANG83 PR1b ops** ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md)):
  new bytecodes `DIV_FLOOR_I64` / `MOD_FLOOR_I64` (floor quotient / remainder;
  zero divisor → `Trap.DivZero`, `MIN / -1` → `Trap.Overflow`, `MIN mod -1` → 0)
  and `TRAP <kind id>` for `trap "<kind>"` (an unregistered kind refuses
  compilation). A trap writes `trap: <kind>` (`generic_jit::trap_message`, the
  same text `vm_core::VMError::Trap` displays) to the error slot and stops.
- **`write_i64`** is `Lowered` on the same footing as `print_i64`/`putchar`:
  `CALL_BUILTIN` to the embedder-registered handler.
- **`CIRInstr::is_pure`** now treats `trap`, `i64_div_floor` and
  `i64_mod_floor` as side-effecting, so `CIROptimizer`'s dead-code pass keeps a
  floor divide whose quotient is unused (removing it would remove its trap).
- `op_support`: the four PR1b ops flip to `Lowered`; the
  `declared_support_matches_what_generic_jit_compiles` check registers
  `write_i64` like the other output builtins.
- **Fixed — JIT failures fail closed (security review, MEDIUM).** A trap,
  floor-division edge or `div` by zero in compiled code used to write the
  error slot and return `Value::Null`; the vm-core handler passed that `Null`
  to the interpreted caller, which kept running, and `execute_with_jit`
  returned `Ok` (the reviewer's repro: `Ok(Some(Int(0)))` with two `mark`s run
  after the trap). Now: new `Backend::take_error() -> Option<VMError>`
  (default `None`); `GenericCirJit` implements it by draining its slot through
  `generic_jit::error_from_message` (`trap: <registered kind>` →
  `VMError::Trap`, `DIV_BY_ZERO_MESSAGE` → `VMError::DivisionByZero`, anything
  else → `VMError::Custom`); the handler `JITCore` registers and
  `JITCore::execute` call it after every run and return `Err`. Draining also
  stops a stale message from shadowing a later failure (`set_error` keeps only
  the first). New `tests/fail_closed.rs` (reviewer's repro now
  `Err(Trap.Overflow)` with 0 marks; trap through an interpreted call chain;
  `div` by zero from an interpreted caller; direct `execute` + no stale slot)
  and `take_error_maps_and_drains_the_slot`.

