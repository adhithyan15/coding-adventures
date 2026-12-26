---
category: Testing & coverage
---

# An in-process stand-in for a dying supervisor must close what the kernel would close, including a seccomp listener still in flight

- **What went wrong.** `TestSandboxExecHeadSupervisorKilledMidStep` (kiln)
  hit its 60 s deadline in CI with no step output at all. The test called
  `Supervisor.Abort()` 700 ms after starting strace, meaning "in the middle
  of the step". On a loaded runner the sandbox had not yet handed the seccomp
  listener over. `Abort` set a flag and closed "the listener", of which there
  was none yet. The receiver then received the listener, stored it, saw the
  flag and stopped, leaving the listener open. The sandbox init's `execve` of
  the step waited on a listener nobody read, and nothing ended it.
- **Why.** `Abort` stood in for the death of `kiln record step`, but a real
  death closes every descriptor the process holds or is about to receive,
  including one queued in a socket. The stand-in closed only what it held at
  that instant. The watchdog did not help, because it watches notifications
  that were received, and none was. The test also used a clock (700 ms) to
  mean an event (after the first execs).
- **The fix.** KILN04 D53: a supervisor that has stopped never holds an open
  listener. The receiver closes the listener on arrival when `Abort` has
  run, so the exec fails with `ENOSYS` and the step ends in about 150 ms. The
  mid-step test now aborts when the sidecar shows the `sleep` exec, and two
  new tests abort before the hand-over, with no timing and no load.
- **What to do differently.** When a test seam simulates a process dying,
  list every resource the kernel would release, including ones still on their
  way, and release each. For a seccomp listener, check every exit of the
  receiving code for "open, and nobody will answer". Trigger a test's fault
  on an observed event, never on elapsed time.
