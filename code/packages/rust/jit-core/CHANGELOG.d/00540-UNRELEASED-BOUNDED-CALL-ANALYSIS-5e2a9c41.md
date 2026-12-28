## Unreleased — 2026-12-28 — compile-time bounds for call compilation (#23695)

Review fixes.

- A function naming more than 256 values is refused before its register kinds
  are solved. That fixed point takes one round per link of a `mov` chain
  written backwards, so it was quadratic on untrusted IIR.
- The callee analysis pays for a function before reading it, so a function
  with `store_reg` is no longer examined for free, or at all once the budget
  is gone.
- Documented that a host JIT handler standing in for a module function must
  keep its result kinds; another kind fails with `CompiledKindMismatch`.
- Corrected the `global_kinds` comment: its sweep does ask about callees and
  spends budget, and discards the answer.
