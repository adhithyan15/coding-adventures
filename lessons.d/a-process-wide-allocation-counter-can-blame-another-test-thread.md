---
category: Rust
---

# A process-wide allocation counter can blame another test thread

A `#[global_allocator]` counter guarded by a process-wide flag counts every
thread in the test process while the flag is enabled. In a Rust integration
test, the test body runs on a libtest worker, while the harness and other
threads can still allocate. A counter can therefore report activity during a
measured closure even when that closure's thread did not allocate.

For an assertion about a synchronous call's caller thread, use a thread-local
allocator tally and measure only the exact call window. Prove that the test is
really using the counting allocator with a same-thread allocation control, and
prove that unrelated work is isolated with a prestarted worker that allocates
while the caller is measured. Set up synchronization before the window, use
bounded waits, and join the worker after measurement.

Do not infer who caused allocations from a process-wide count alone. Without
per-thread observations or allocation stacks, an earlier aggregate failure
cannot be assigned conclusively to the subject or to the harness.
