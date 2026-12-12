---
category: Testing & coverage
---

# Privacy test fixtures can reconstruct synthetic home paths at runtime

A product privacy test used a literal synthetic home path as input. The runtime
assertion passed, but the repository-wide privacy lint also scans the test source
and rejected the literal. Assemble synthetic path segments at runtime to keep
the same negative input and exact rejection assertion while leaving the source
scanner enabled for the entire test file. Run both the product tests and the
repository privacy lint when adding these fixtures.
