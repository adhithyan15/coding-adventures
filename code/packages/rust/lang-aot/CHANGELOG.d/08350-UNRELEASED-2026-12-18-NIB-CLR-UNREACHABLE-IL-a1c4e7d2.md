---
## Unreleased - 2026-12-18 (nib-conformance: CLR unreachable IL, #21506)

* The CLR column no longer fails `spec-accepted-programs-table-11`
  (`return 1; let d: u8 = 2;`): `iir-to-cil-bytecode` stops emitting IL that
  follows an unconditional terminator. The same fix flips six CLR rows that
  were attributed to #21475 (if/else with `return` in both arms), so `clr` is
  dropped from the #21475 attribution rule in `defects.rs` and the stale
  `#21506` `Found` entry is removed.
* New run rows (family `control-flow`): `unreachable-after-return-in-if`,
  `unreachable-after-return-if-not-taken`, `unreachable-after-return-in-for`
  and `unreachable-after-trailing-return`. Nib has no `break`/`continue`, so a
  `return` inside a `for` is its loop exit.
* Ledger regenerated with `NIB_CONFORMANCE=gen`; CLR pass count 346 -> 357.
* Not added: a dead statement after `return` in a *called* function
  (`fn f(x: u8) -> u8 { return x; let d: u8 = 1; }`) is a separate LLVM defect
  (`expected instruction opcode`) and a JIT `partial-jit`; reported, not hidden.
