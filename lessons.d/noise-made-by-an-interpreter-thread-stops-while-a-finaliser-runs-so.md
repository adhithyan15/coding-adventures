---
category: Testing & coverage
---

# Noise made by an interpreter thread stops while a finaliser runs, so the blocking test passes vacuously

### What went wrong

A test checked that a garbage-collected serial link closes without waiting for
the line to go quiet. The fake board's noise came from a Ruby thread. The
finaliser runs with Ruby's global lock held, so that thread could not run, the
line was quiet, and the test passed even with the wait left in.

### What to do

Produce the noise in another process. Run the negative control (restore the
waiting behaviour and see the test fail) before trusting a timing test.
