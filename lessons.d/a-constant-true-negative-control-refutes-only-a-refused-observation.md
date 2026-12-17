---
category: Testing & coverage
---

# A constant-true negative control refutes only a refused observation

The first return-policy binding applied `assert_ne!(true, record.ok)` to every
source case. That assertion necessarily fails on correct accepted cases; it
tests the harness rather than demonstrating a bad model decision.

Keep one actual, nonvacuously refused checker observation immutable. Compare
the correct model, a deliberately wrong admitted input, and an actually parsed
and type-checked constant-true model against that same observation. Require the
two negative controls to disagree and the correct model to agree. A parser or
setup refusal is not a product regression, and a finite control is not a proof
of all source programs.
