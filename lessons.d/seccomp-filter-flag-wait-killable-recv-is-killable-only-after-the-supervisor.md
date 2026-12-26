---
category: Testing & coverage
---

# SECCOMP_FILTER_FLAG_WAIT_KILLABLE_RECV is killable only after the supervisor's RECV, so a signal before it still restarts the call

- **What went wrong.** KILN04 D48 stated that with a killable seccomp listener
  there is "no `ERESTARTSYS` in the trace, no restart". The trace parser
  refuses any `= ? ERESTARTSYS`, and nothing expected one on an exec. Under load,
  `TestSandboxExecNotifyRealStrace` failed within a few hundred loaded runs. The init's
  Go runtime sent itself SIGURG (async preemption) while its `execve` waited
  for the listener, and strace printed `= ? ERESTARTSYS` and then the same
  `execve` again.
- **Why.** In `kernel/seccomp.c`, `should_sleep_killable` is true only when the
  notification's state is at least `SECCOMP_NOTIFY_SENT`, which only
  `SECCOMP_IOCTL_NOTIF_RECV` sets. Until the supervisor receives the
  notification, the wait is `wait_for_completion_interruptible`. Any signal
  then unlinks the notification, so the supervisor never sees it, and skips the
  call with `-ERESTARTSYS`. The flag's name suggests the whole wait is
  killable, but only the time after the RECV is.
- **The fix.** KILN04 D52 accepts the attempt when the pid's next call is its
  byte-identical restart.
- **What to do differently.** Read the kernel function before writing "the
  kernel guarantees X" into a spec, and quote the condition, not the flag's
  name. A real-kernel test that pins "this never happens" needs a loaded
  `-count` run (hundreds of iterations, CPUs busy) before the claim is trusted.
