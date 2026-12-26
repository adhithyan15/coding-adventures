## Unreleased — 2026-12-26 — call-result kinds no longer under-approximated (#23695)

Security review fixes.

- `f32` hints compute floats, as `f64` does, `neg` included.
- A function with `store_reg` returns "anything".
- Compiled code checks on entry that each global it relies on still holds a
  kind the module could store; a VM with opcode extensions compiles no `call`.
- A callee that returns nothing where a value was proved now fails with
  `CompiledKindMismatch` in place of leaving the register's old word.
- The analysis is bounded by instruction visits, and one `ModuleCallees`
  serves a whole compilation pass.
