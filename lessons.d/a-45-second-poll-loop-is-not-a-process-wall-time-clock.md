---
category: Testing & coverage
---

# A 45-second poll loop is not a process wall-time clock

**What went wrong.** A benchmark wrapper slept for 45 seconds between
`Popen.poll()` checks and recorded elapsed time only after noticing exit. The
regular-group test actually reported 368.04 seconds, but the wrapper printed
405.027 seconds; the extra 37 seconds were monitoring delay, not compilation or
test work. Short commands were reported as exactly 45 seconds even when Cargo
reported only a few seconds of work.

**The fix.** Use the test harness's reported duration to compare equivalent
test groups. Add Cargo's reported build time separately, and label their sum as
an approximate phase duration when exact process wall was not captured.

**Do differently.** To measure real command wall time while still emitting
heartbeats, wait for the process in a helper thread and record its completion
timestamp, or wrap the process in a real timer. Never treat the next poll tick
as the process exit time; clearly label any observer delay.
