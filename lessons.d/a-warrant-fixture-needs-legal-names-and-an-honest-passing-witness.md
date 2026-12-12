---
category: Testing & coverage
---

# A Warrant fixture needs legal names and an honest passing witness

The first D021a fixture used `count` as a variant field name, but the Warrant v1 checker reserves it as a function, so the full generator suite rejected the fixture. It also started with a claim that was already false for the honest operation; a faulted failure would not show that the mutation caused the failure.

Use names accepted by the current grammar and type checker, then establish the witness before injecting a fault: the natural successor example must pass with `Fault::None` and fail with the targeted fault. Run the same generated suite in both modes. For large state domains, prefer a ground example over a claim whose exhaustive binders cannot fit the approved budget.
