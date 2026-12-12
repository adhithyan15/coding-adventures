---
category: Compiler / VM / language pipeline
---

# Map signal polarity, not pin names, when lowering generic cells to a real library

tech-mapping renamed HNL `DFF_R.R` to Sky130 `RESET_B` by pin name only. HNL's R is active-high; `RESET_B` is active-low (the `_B` suffix), so every mapped flop was held in reset and every `ebufn` drove when it should float. A rename table cannot express this, and a pin-name audit would never catch it.

Fix: give the mapping an explicit polarity table (`DEFAULT_INVERTED_PINS`) and insert one shared `inv_1` per source net. Do this whenever lowering generic cells to a real library: for each mapped pin ask which level means "active", not just what the pin is called. Test it behaviourally (a tiny pin-semantics model of the library cells, generic vs mapped, all input combinations), not by asserting pin names. Also check that a later peephole pass (INV-INV cancellation) counts every reader of a net, not just inverters, or it can silently undo or corrupt the fix.
