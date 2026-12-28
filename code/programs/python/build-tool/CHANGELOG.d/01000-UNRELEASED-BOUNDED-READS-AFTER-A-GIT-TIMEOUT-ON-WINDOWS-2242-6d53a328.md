## Unreleased - bounded reads after a git timeout on Windows (#22422)

- `gitexec._run` now starts git with `Popen` and `communicate(timeout)`.
  It no longer uses `subprocess.run`.
- **Why.** When the timeout passed, CPython's `run()` killed git. Then, on
  Windows only, it called `communicate()` again with no timeout to collect
  what was left. A process git started, such as a hook or a helper, can
  inherit the pipes and hold them open after git is gone, and that second
  read waited for as long as it lived.
- **Now.** Every platform does what `run()` already did on POSIX: kill
  git, reap it, and raise `TimeoutExpired` without reading again. A pipe
  held open after git exits also ends in `TimeoutExpired` at the timeout,
  never in a short answer.
- The security review's follow-ups:
  - On POSIX, the pipes are closed after the kill. There are no reader
    threads there, so the close cannot block. Windows still leaves them to
    its reader threads.
  - Git is killed on any exception during the read, not only on a timeout.
    `subprocess.run` did the same.
  - Missing output is reported as a failure with exit code 128. On Windows
    a failed reader thread leaves its output as `None`, even when git
    exited 0.
- **Tests.**
  - A fake git that leaves a child holding its pipes ends in
    `TimeoutExpired` within the bound, and the test kills the child
    afterwards.
  - Negative control, checked by hand rather than as a test: putting back
    `run()`'s Windows behaviour (a second `communicate()` after the kill)
    fails the test's time bound.
  - Control: a fake git that closes its pipes is read in full, exit code
    included.
  - On POSIX, a timed-out git is reaped and its pipes are closed.
  - An interrupt during the read still kills git.
  - Output that was not read, exit code 0 or not, is a failure.
  - The three tests that checked `subprocess.run`'s arguments now record
    them through a stand-in `Popen` (`_RecordingPopen`) that starts
    nothing.

