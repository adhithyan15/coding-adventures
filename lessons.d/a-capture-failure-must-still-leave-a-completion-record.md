---
category: Testing & coverage
---

# A capture failure must still leave a completion record

A validation wrapper used a throwing disk-usage command while assembling its
final result. When that measurement failed, it left no result record and lost
the command exit and monitor observations. Completed inner test fragments did
not establish overall validation success.

Persist launch, stream and measurement failures through a finalization path.
Test final-measurement and launch errors with real owned subprocesses and narrow
injected samplers. Treat files that disappear during a sampled walk explicitly;
other filesystem errors must fail closed. Record the sampled nature of disk
usage and preserve incomplete attempts without relabeling them as passes.
