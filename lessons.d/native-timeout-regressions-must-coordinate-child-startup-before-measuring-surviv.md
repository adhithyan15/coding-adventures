---
category: Testing & coverage
---

# Native timeout regressions must coordinate child startup before measuring survival

The PR #20917 hosted timeout regression saw its marker and failed even though
the same test passed repeatedly with the runner's Bubblewrap 0.11.1 binary.
The old fixture let its child write after a fixed 1.5-second sleep while the
caller used a 0.5-second timeout. Delaying the host's wait call reproduces the
failure: the marker can be written before timeout handling, and the later
existence assertion cannot tell when the write happened.

Coordinate readiness, then let only the host release the marker writer after
timeout handling returns. A positive live-child control and a deliberate
cleanup-omission fault control must prove that the probe can observe survival.
Exercise delayed host waiting too. Keep waits bounded and keep production
isolation, timeout budgets, and the marker-refusal assertion unchanged. A
queued PR still needs a durable follow-up watch; local passes are not a
substitute for monitoring the current hosted head.
