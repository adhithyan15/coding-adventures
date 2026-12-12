---
category: Rust
---

# A bounded reader observer fixture must model every earlier dispatch

In a callback test for a later declaration, I described only that declaration in the
expected event sequence even though the fixture first dispatched an axiom. The reader
correctly reported a mismatch on the axiom and never reached the intended assertion.
Build an independent ordered descriptor for every dispatch in the fixture, including
prefix declarations before a kernel-rejected call. Keep the expected descriptors outside
the callback, compare the borrowed typed arguments while their store is live, and latch
unsupported shapes or resource overflow as inconclusive instead of retaining partial
events or comparing store-local handles later.
