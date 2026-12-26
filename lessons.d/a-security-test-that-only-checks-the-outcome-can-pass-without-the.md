---
category: Testing & coverage
---

# A security test that only checks the outcome can pass without the hostile fake ever running

The gate's summary-forging test passed against the unfixed code: its fake report
named no pack, so the comparison returned before the hostile `BUILD` fake was
called, and `Comparison.Ran` was already true. Record in the fake that it ran
and assert it, and run every new security test once against the unfixed code
to see it fail.
