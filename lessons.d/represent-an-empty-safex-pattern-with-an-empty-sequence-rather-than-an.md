---
category: Testing & coverage
---

# Represent an empty SafeX pattern with an empty sequence rather than an empty literal

A new scalar-advancement regression used `Ir::literal("")` to request an
empty match. The validator correctly rejected that malformed IR, so the
expected optimization regression was never exercised. This failed setup is
not a semantic red test.

Use `Ir::seq(&[])`, the existing empty-pattern representation, and preserve
validation. Retain the failed setup separately, rerun the exact regression
against unchanged eager runtime code, and only call it red when it reaches
the expected peek-count assertion. Read the IR validator and existing nullable
fixtures before constructing boundary cases.
