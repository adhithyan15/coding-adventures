---
category: Testing & coverage
---

# A stack-safety fixture must separate conservative compile admission from traversal safety

The first full singleton-literal-view VM BUILD passed the 182 trace units and
earlier integration suites, then failed `deep_trees_need_no_stack`. Its million
levels alternate singleton sequence, choice, and repeat. The old ten-million
compile-work allowance covered lowering, but the new documented recognition
price conservatively reserves original subtree depth for candidate arms. That
price correctly refused this artificial tree before lowering.

Keep the admission behavior visible: the fixture now asserts the old allowance
returns `SFX-LIM-004`. Then give this stack-only check the maximal compile-work
allowance while preserving its node/depth limits and 64 KiB worker stack. Small
separate boundary tests continue to check exact recognition prices and refusals.
Do not reduce a real resource price merely to preserve an incidental budget in
a test whose purpose is recursion safety. Retain the original failed BUILD log
and rerun qualification after the fixture correction.
