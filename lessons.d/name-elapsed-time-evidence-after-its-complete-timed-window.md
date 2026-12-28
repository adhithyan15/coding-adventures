---
category: Rust
---

# Name elapsed-time evidence after its complete timed window

A profiling coordinator started a wall timer before launching a native child
and stopped it after reading and grouping the child's JSON rows. The report
called this native-process time, although it included launch and reporting work.
Label that value run-stage wall time. Per-call elapsed samples from the child's
own timed loop were unaffected. If both windows matter, capture launch/wait
elapsed immediately after subprocess completion and record reporting elapsed
separately; retain the raw rows and correct labels without rerunning or silently
rewriting the original measurements.
