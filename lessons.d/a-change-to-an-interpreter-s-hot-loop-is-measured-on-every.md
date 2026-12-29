---
category: Compiler / VM / language pipeline
---

# A change to an interpreter's hot loop is measured on every CPU it ships on, because the same source moved in opposite directions on two

**What happened.** The Board VM runtime stopped checking its instruction
budget before every instruction: the loop now does one add per instruction
and checks at backward jumps (BVM03, "Instruction Budget"). That is strictly
less work, and on the Cortex-M4 and Cortex-M0+ it measured faster. On the
ESP32's Xtensa LX6 the first version measured *slower* than the code it
replaced: 1,414 CPU cycles per lap of a pin-toggling loop against 1,380.

Nothing was wrong with the algorithm. The compiler kept the new counter in a
register, which on that target pushed something else in a 3.7 KB dispatch
function out of one. A second formulation with the same behaviour (count
before decoding, and keep the end-of-slice accounting out of line so the
counter lives in memory) measured 1,319 on the Xtensa and 1,429 against
1,346 on the Cortex-M0+. Each formulation was the best on one CPU and the
worst on another. Three further formulations were tried on the Xtensa and
landed between 1,367 and 1,407.

**The fix.** Both formulations ship, selected by a cargo feature
(`meter-in-memory`); the tests run under both; the benchmark firmware turns
the feature on for the ESP32 only; the spec carries the table.

**Do differently.**

- A change to a hot loop is not done until it has been measured on every
  CPU architecture the loop ships on. "It does less work" predicts the
  direction on none of them.
- Measure before and after from clean commits in one session, and on a
  target with a small instruction cache check that the difference is not a
  layout effect (here: no cache-set conflict in either image).
- When two formulations trade places between targets, keep both behind a
  switch and test both, instead of choosing the one that wins on the board
  that happens to be on the desk.
- Expect the choice to go stale: it belongs to one compiler version and one
  layout. Re-measure when the loop or the toolchain changes.
