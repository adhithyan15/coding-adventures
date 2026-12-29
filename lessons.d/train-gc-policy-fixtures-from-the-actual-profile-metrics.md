---
category: Testing & coverage
---

# Train GC policy fixtures from the actual profile metrics

Before designing allocations to select a collector, read how its profile records
each signal. A proposed fixture retained a large payload and freed small ones to
combine low survival with low fragmentation. That would not work here:
`GcProfile::record_cycle` computes both survival and fragmentation from object
counts, so changing payload sizes cannot separate those signals.

Use real collection history to exercise the moving average instead. Five
zero-survival cycles followed by one cycle retaining seven of ten objects give
a survival EMA of 0.14 and final fragmentation of 0.3. Assert the actual policy
predicates before entering the native safepoint; do not override profile fields.
The incorrect setup was corrected during source review, before any test run.
