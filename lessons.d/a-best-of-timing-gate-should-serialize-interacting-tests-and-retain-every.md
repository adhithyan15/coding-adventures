---
category: Testing & coverage
---

# A best-of timing gate should serialize interacting tests and retain every sample

The LZW encoder-cost gate compares best-of-five 256 KiB runs with best-of-two 4 MiB runs. Two macOS CI runs exceeded its strict ratio bound: 62.650291 ms / 3.229772333 s (51.6×), then 54.248458 ms / 2.926105292 s (53.9×). The failures are real observations, but neither log establishes why the samples scaled that way. Treating them as harmless flakiness or raising the threshold would discard evidence without explaining it.

The same integration binary contains a reference-encoder test that performs its own compression work, and the default test harness may run it concurrently with the timing test. The CI logs do not establish whether that overlap occurred during the measured calls. A test-local mutex acquired before setup by both tests prevents that possible overlap. It does not isolate the host, serialize other processes, or establish a performance cause. Keep the lock wait, input setup, output inspection, buffer drop, and diagnostics outside each timed `compress` call. Record all seven durations as well as both minima and the ratio, so a later failure can be investigated without losing the discarded samples.

Preserve the existing inputs, run counts, order, strict ratio, and output-size check. A changed threshold, retry, or successful run cannot erase an earlier failure. A timing ratio is an empirical guard for this workload, not proof of asymptotic complexity or performance on every platform; native macOS CI remains necessary for the macOS claim.
