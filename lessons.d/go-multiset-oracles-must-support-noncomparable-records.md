---
category: Testing & coverage
---

# Go multiset oracles must support noncomparable records

A Go struct is usable as a map key only when every field is comparable. Adding a slice for provenance or ordering metadata can make an analyzer result type non-comparable, even if a test only intends to compare the records as a multiset.

For small test oracles, match each expected record to one unmatched actual record with `reflect.DeepEqual`. Track consumed entries so duplicates retain their multiplicity. This avoids changing production types just to satisfy test bookkeeping, and it keeps the oracle sensitive to all fields.
