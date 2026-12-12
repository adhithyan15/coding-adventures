---
category: Supply chain & CI pinning
---

# A candidate must preserve pinned preimages before additive edits

A private implementation candidate was built from a stale local snapshot. Its helper silently changed an existing command API, and its test edit replaced legacy regression tests. Focused tests on that snapshot did not establish compatibility with the actual pinned main revision.

Before reusing a private candidate, obtain every touched source preimage from the exact pinned tree through an authenticated immutable view or pinned REST. Compare the existing functions, classes, and tests against those preimages. Apply the new code additively, assert unchanged preimages and ASTs, and record the exact hashes and tree identity. Treat results from a stale candidate as historical until the rebased source and tests have passed fresh gates.
