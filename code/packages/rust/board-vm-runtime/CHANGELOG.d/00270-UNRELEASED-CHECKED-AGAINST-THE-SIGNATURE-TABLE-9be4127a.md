## Unreleased — the interpreter is checked against the signature table

- No behaviour change. `src/signature_tests.rs` drives every row of
  `board_vm_ir::signature` through the dispatch loop: each value fault with
  the operands it leaves popped and its place in the test order, no fault
  that is not listed, every operand's accepted set, every result, which calls
  close a handle, which are budget check points, and that no arm depends on
  which member of an accepted set an operand's tag is.
- A compile-time assertion ties `returns_at_once` to the table.
- Tests for the programs BVM25's adversarial review used against this
  interpreter: a local that changes type between laps, a handle copy across
  a generation wrap, copied constants before a jump, a bottom-tested loop and
  a backward jump with a local unassigned.
