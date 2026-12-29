## Unreleased - 2026-12-26 - `throw_ref` pops one operand

`throw_ref` was listed with `stack_pop: 0`. Its type is
`[t1* exnref] -> [t2*]`, so the `exnref` is a fixed operand. Nothing reads
`stack_pop` outside this crate, so no decoded or emitted byte changes.

