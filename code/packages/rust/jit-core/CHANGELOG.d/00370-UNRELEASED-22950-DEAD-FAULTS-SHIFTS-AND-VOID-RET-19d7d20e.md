## Unreleased — #22950 — the optimiser and `ret` keep what the interpreter does

- Fix: `JITCore` no longer lets dead-code elimination remove an instruction
  that can fail (only constants and moves are removed), and folds a literal
  `shl` / `shr` only for a non-negative value and an amount in 0..=63, outside
  which the fold disagreed with vm-core. `ret x` hinted `void` is `ReturnKindMismatch`: it lowered to a
  `ret_void` that lost `x`.
