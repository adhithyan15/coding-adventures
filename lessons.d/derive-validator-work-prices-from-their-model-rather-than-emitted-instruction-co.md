---
category: Testing & coverage
---

# Derive validator work prices from their model rather than emitted instruction counts

A mixed-arm trie pricing test incorrectly gave a set the same two work steps as
a one-scalar literal. In the existing validator, the set has zero node work
plus one administrative step; a literal pays its scalar count plus that step.
The expected exact aggregate threshold was one step too high. The test failed
when its supposedly short budget still admitted the IR.

Read each node's existing work recurrence when deriving boundary fixtures and
check it against the pinned baseline source. Correct the fixture and preserve
the failed run separately. Do not change a production fee, raise a limit or
describe an incorrect expected boundary as an optimization regression.
