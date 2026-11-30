---
category: Testing & coverage
---

# A checker and its generator must share the same fault eligibility predicate

A new CC11 path recognized an exact `(Out, Impl)` operation and required the
tuple-slot final-field fault. The checker did not apply the generator's actual
eligibility rule, which requires the state record to have at least two numeric
fields. A one-numeric-field record therefore passed component checking even
though the evidence generator refused to build the advertised control.

**Do instead:** expose and reuse the generator's checked eligibility predicate
in the checker. Test a valid two-numeric-field result and a near-positive with
only one numeric field. For generated evidence, run the real harness and verify
the exact registered positive TAP point and exact-target negative control.
Checking only a transformed document or a matching fault string does not prove
that the contract-owned claim and generated control are eligible together.
