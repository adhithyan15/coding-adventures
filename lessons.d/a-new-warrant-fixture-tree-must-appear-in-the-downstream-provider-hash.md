---
category: Testing & coverage
---

# A new Warrant fixture tree must appear in the downstream provider hash contract

The first v2 Warrant syntax corpus passed the direct build selection and cache
tests. The full build-tool suite then found that the Board VM protocol test
still expected the previous Warrant provider tree inventory.

When adding an externally tracked Warrant fixture directory, include it in
the provider's declared inputs, its tree hashing registration, and the
downstream inventory test. Mutate the fixture by itself in that test and
verify both the provider hash and the dependent protocol hash change.
