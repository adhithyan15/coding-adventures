---
category: Testing & coverage
---

# Run wall-time metering checks without competing CPU-heavy builds

Two complete SafeX VM qualification runs shared a four-CPU cgroup quota. The
single-atom look branch's sparse-mark case took 9.764 seconds against its
6.194-second allowance; the same memo implementation's sibling run took
3.952 seconds and passed. The failed call's memory and charged-unit checks
passed. This observation alone does not establish that contention is the
only cause or justify treating the failed suite as passed.

Finish competing builds, recheck the failed case in isolation, and complete
the required suite before recording qualification. Use fixed CPU affinity and
quiet intervals for paired performance measurements. A wall-time failure
under load needs an explained rerun, not a relaxed allowance.

With competing runs finished, the unchanged isolated sparse-mark test passed:
2.274 seconds for the first paced call against 6.194 seconds allowed, and
2.523 seconds for the second against 12.344 seconds allowed. The isolated
result does not replace completion of the full branch qualification.
