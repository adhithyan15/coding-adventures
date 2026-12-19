---
category: Testing & coverage
---

# Validate container kinds before length and separate booleans from numeric weights

The NN59 captured-output checker called len on inference compilations and
forwards before confirming list types. Ordinary JSON null, true and0 produced
six unexpected TypeErrors instead of its declared ContractError. Validate the
container kind first, then cardinality, then elements and indexing.

The same checker compared observed unit-edge weights with1.0 using ordinary
Python equality. True equals1 in Python, so two changed JSON booleans were
admitted. State the numeric representation contract before tests/fix: finite
integer1 and float1.0 are legitimate equivalent encodings; true is a separate
boolean kind. Use an exact numeric-kind check before the existing value
comparison, not a blanket float-only rule.

Retain actual malformed-container exception regressions, both false admissions
and integer compatibility positives. Scope the repair to the observed boundary;
these tests and coverage do not establish exhaustive source or CWE proof.
