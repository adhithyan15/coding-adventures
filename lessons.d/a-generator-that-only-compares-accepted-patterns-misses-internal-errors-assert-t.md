---
category: Testing & coverage
---

# A generator that only compares accepted patterns misses internal errors: assert that no source yields one

In `safex-lang`, 12,000 generated round trips, 12,000 behaviour cases and two
fuzz runs all passed while `exactly 0 of "a", separated by ","` and a capture
inside `optionally wrapped in` ended in `SFX-INT-001`: the lowering left an
unreachable node, or copied a capture. A refusal looks like an ordinary outcome
unless the harness says which refusals are bugs. Compile every generated source,
including the senseless ones, and fail on any internal-error code, in the fuzz
target too. A lowering that copies or drops a subtree needs a test at counts 0
and 1.
