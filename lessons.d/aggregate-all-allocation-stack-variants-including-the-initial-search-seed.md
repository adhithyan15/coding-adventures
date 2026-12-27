---
category: Testing & coverage
---

# Aggregate all allocation stack variants including the initial search seed

A heap-profile summary counted the steady-state capture initialization
stacks but initially omitted two single-block points from the first search
seed. The full scoped JSON was correct; manually written prose was two blocks
short. Both call sites reached the same helper under different parent stacks.
Aggregate every in-scope point and derive/check prose from those totals rather
than copying only the largest rows. Keep allocated totals separate from live
memory and do not sum overlapping inclusive instruction costs.
