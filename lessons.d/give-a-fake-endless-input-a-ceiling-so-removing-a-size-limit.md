---
category: Testing & coverage
---

# Give a fake endless input a ceiling, so removing a size limit fails the test instead of the machine

A test of a bounded read fed the reader a source that never ended. Run as a
negative control, with the bound removed, `read_to_end` grew to 13.5 GB and
the kernel killed the test binary, under a memory limit shared with other
work. A `timeout` did not help: memory filled long before it.

The fix is a source that is far larger than the limit but finite (four times
the limit), and that counts what was taken. Without the bound the test now
fails on an assertion, in milliseconds and a few MiB.

Before running any negative control that removes a resource limit, ask what
the test does without it: every input must be finite, and the worst case
must fit in memory and in the stack.
