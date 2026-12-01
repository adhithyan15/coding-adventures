---
category: Testing & coverage
---

# Every declared repository input must exist before hashing its package

A fallback hash test changed each repository input one at a time but created the
next input only immediately before its own iteration. The hasher validates and
reads the complete declared input set on every hash, so the first hash failed
because a later registered file did not exist yet.

Create every declared input before computing the baseline hash. Then mutate one
input, compare hashes, and restore or advance it before checking the next input.
