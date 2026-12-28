---
category: Testing & coverage
---

# Explicit feature-slot vectors expose skipped-channel mapping errors

The sensor-gap baseline's seven indoor temperature inputs are selected from
nine room channels: T1, T2, T3, T5, T7, T8, and T9. A test helper initially
derived feature positions from room indexes. That put T7, T8, and T9 into
slots 5, 6, and 7 instead of contiguous feature slots 4, 5, and 6. Tests using
only the first three or four neighbors passed and did not expose the shift.

When a feature list skips source channels, write one independent expected
vector with every selected channel populated. State the source-to-feature map
explicitly, then add a partial-common vector that makes a current channel
present while its anchor value is missing. This checks selection, order, and
the common-observation rule without reusing the production indexing helper.
