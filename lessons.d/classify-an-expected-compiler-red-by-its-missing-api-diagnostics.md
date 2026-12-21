---
category: Testing & coverage
---

# Classify an expected compiler red by its missing API diagnostics

A D21j expected-red wrapper demanded TypeScript exit code2, but the package's
`noEmitOnError` configuration returned1. Its saved diagnostics correctly refused
the absent context APIs: TS2724 for `verifySnapshotReadContext` and TS2305 for
`registerSnapshotContext`. The wrapper assertion failed even though the intended
pre-runtime API failure had occurred; no test body executed.

Preserve the original diagnostic log. Classify a compiler red using a nonzero
exit and the exact missing APIs, accounting for suggestion diagnostics and emit
policy. When the wrapper omitted its return-code record, a separate owned tree
of the exact committed pre-runtime inputs reproduced exit1 and those same two
diagnostics. Record that reproduction as confirmation, not as a replacement for
the original tests-before-runtime chronology.
