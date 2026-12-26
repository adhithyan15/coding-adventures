# A supervisor stopped before the hand-over no longer leaves the step waiting (KILN04 D53)

`TestSandboxExecHeadSupervisorKilledMidStep` failed in CI (`build
(ubuntu-latest)`, on an unrelated pull request) at its 60 s deadline. The step
had printed nothing, and the sidecar held only its header.

- **The cause.** The test stopped the exec-head supervisor (`Abort`) 700 ms
  after starting strace. On a loaded runner that was before the sandbox had
  handed the seccomp listener over. `Abort` closed nothing, because there was
  no listener yet. The receiver then received the listener, kept it open and
  stopped. The sandbox init's `execve` of the step waited for an answer that
  could not come, and nothing killed it.
- **The fix (`internal/exechead`).** The receiver closes the listener on
  arrival when `Abort` has already run, so a stopped supervisor never holds an
  open listener. The init's exec then fails with `ENOSYS`, the sandbox prints
  "the listener is gone" and exits 125, and the step ends unclean
  (`exechead-failed`) in about 150 ms. The receive loop also checks for
  `Abort` before it reads a failed `NOTIF_RECV` as a hang-up.
- **Scope.** `Abort` is a test seam. `kiln record step` never calls it, and
  when that process really dies the kernel closes the socket and the listener
  with it. No recorded step could hang this way, and no sidecar format,
  recorder version or accept set changes.
- **Tests.** `TestAbortBeforeTheHandoverClosesTheListenerOnArrival` (no
  sandbox; fails without the fix) and
  `TestSandboxExecHeadSupervisorKilledBeforeTheHandover` (real sandbox and
  strace; hung for its whole deadline without the fix) force the order, so
  they need no load. The mid-step test now stops the supervisor when the
  sidecar shows the exec of `sleep`, not at 700 ms on the clock.
