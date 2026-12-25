---
category: Testing & coverage
---

# A trace rule that forbids something the Go runtime may do at any time will fail at random under load

Kiln's trace model said the Go sandbox helper makes no traced call after it
spawns the init child, and the helper "started all its threads first" to keep
that promise. Go has no way to promise it: the scheduler starts an OS thread
whenever it has work and no idle one. On a loaded 4-CPU machine about one run
in 4,000 cloned a thread after the spawn and was refused as
`helper-activity` (#22697). It looked like a test flake; it was a real
`record step` that would have been voided. The fix is KILN04 D51.

### What to do differently

- When a rule constrains a program written in a managed runtime, ask what the
  runtime itself may do at any time (threads, preemption signals, cgroup
  reads). Warm-up code only lowers the rate; it is not a guarantee.
- Reproduce a rare trace refusal with a tight loop of the one traced command
  (about 10 per second), saving every refused trace, not by rerunning a whole
  test that takes a minute per sample. Then commit the captured trace as a
  fixture, so the regression test needs no load.
