---
category: Testing & coverage
---

# When a runtime starts cleaning up after a fault itself, a reference trace must separate its cleanup from the program's effects

### What went wrong

`board-vm-eject`'s differential test runs each generated program twice, once
on the interpreter with a recording HAL and once as ejected C, and requires
the same trace of hardware calls. BVM22 step 1 made the interpreter release
everything a faulted run holds before it returns. After that, every
fault-injected case failed. The interpreter's trace now ended with closes the
C function never makes, because native ejection leaves cleanup to the
firmware around it. The same change broke the tcp-server custody tests in a
quieter way. They injected one close failure to reach "cleanup pending". The
runtime's own release now used up that failure, and the server's retry then
succeeded. The tests waited for an error that never came and failed only on
their one-second deadline.

### What was done

The recording HAL marks the moment the injected failure happens. Every call
after it is the runtime's release, not the program. The test compares only
the program's part with the C trace. It checks the release part separately:
exactly one close for each pin open at the failure. The tcp-server tests
inject one close failure per attempt that now happens: the run's release and
the server's.

### What to do

- When a lower layer gains its own cleanup or retry, find every test that
  counts injected failures or compares traces across layers. Each injected
  failure now has one more consumer.
- Do not drop the extra events to make a differential test pass. Split the
  trace at a point the fake can observe, and assert the split-off part
  exactly.
