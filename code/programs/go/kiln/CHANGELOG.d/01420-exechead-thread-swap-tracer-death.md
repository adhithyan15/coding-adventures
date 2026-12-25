# The thread-swap exec-head test judges each exec, not a total of 30

Issue #22444. `TestSandboxExecHeadThreadSwapNeverFalselyConfirms` once failed
under load with "25 lines for the raced exec and 24 reports, want 30 each".
The issue kept only those counts. It was reproduced with the same shape; the
original failure is inferred to be the same race.

The reproduction (1 of 480 loaded runs) gave 16 lines and 15 reports. In it,
strace had died half way through the step with its known
`PTRACE_LISTEN: Input/output error` race, and `--kill-on-exit` took the step
with it. Every notification the supervisor received had a line, and the last
line, for the exec in flight, was `timeout`.

- **Recording is unchanged.** Any strace stderr already makes the step
  unclean, so such a step is not recorded.
- **Fixed: `Result.Dropped` missed one case.** A notification that stopped
  being valid while its thread group was being set up got no line and was not
  counted. It is now.
- **The test judges exec by exec.** Each probe prints `try=<k>` before its
  exec. `judgeThreadSwap` requires, for every try that ran, exactly one line
  from the probe's own thread group, a report of the inode that ran, and that
  a `confirmed` line names that inode, and that no exec that ran is `failed`.
- **The supervisor's counts must balance** on every attempt:
  `Notified == Lines + Dropped`, with `Dropped` 0 in a complete run and at most
  1 (the call in flight) in a cut one.
- **A cut-short run is judged too**, and only when strace's stderr is exactly
  that race. Its last try may have no report and then at most one line. The
  step is then run again, three times in all at most (the bound the other
  real-strace tests use), so that all 30 tries are judged.
- **Negative controls.** `TestJudgeThreadSwap` plants a missing line, a doubled
  line, a wrong inode or status, a failed execve, a stray line, a missing
  report and counts that do not balance.
