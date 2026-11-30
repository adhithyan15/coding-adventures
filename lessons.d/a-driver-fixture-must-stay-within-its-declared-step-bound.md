---
category: Testing & coverage
---

# A driver fixture must stay within its declared step bound

When a new fixture exercises a WX-F driver, choose inputs that satisfy the
driver adapter's declared step limit. An unbounded list can be rejected before
the intended operation or sabotage control runs, which tests the fixture's
invalid domain instead of the behavior under review. Keep the claim's domain
explicit, bound each element too when the driver processes element contents,
and require each declared control to fail the actual independent comparison.

For a two-chunk fixture, compare the driven result with an independent
one-shot operation over the concatenated bytes. Comparing the driven call
with itself is tautological, so dropping or reordering chunks may go unnoticed.
