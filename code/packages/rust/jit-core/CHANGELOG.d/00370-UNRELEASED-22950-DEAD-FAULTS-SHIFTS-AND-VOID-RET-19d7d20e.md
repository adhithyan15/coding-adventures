## Unreleased — #22950 — the optimiser and `ret` keep what the interpreter does

- Fix: `JITCore` no longer lets dead-code elimination remove an instruction
  that can fail (only constants and moves are removed), nor folds a literal
  `shl` / `shr`, whose fold disagreed with vm-core on negative values and
  amounts. `ret x` hinted `void` is `ReturnKindMismatch`: it lowered to a
  `ret_void` that lost `x`.
