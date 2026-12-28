---
category: Testing & coverage
---

# Owned split fakes must match task boundary formulas

A manually constructed `SplitAssignment` can make an owned-row regression fail
before it reaches the behavior under test. The task contract derives the
shortest-gap maximum as `stop_step - min(GAP_STEPS)` and the first eligible
start as `first_step + PURGE_STEPS`. Build fixtures with those formulas and
keep fixture/setup failures separate from product failures.
