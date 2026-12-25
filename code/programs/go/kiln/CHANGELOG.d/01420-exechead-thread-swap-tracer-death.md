# The thread-swap exec-head test judges each exec, not a total of 30

Issue #22444. `TestSandboxExecHeadThreadSwapNeverFalselyConfirms` once failed
under load with "25 lines for the raced exec and 24 reports, want 30 each".
The audit log had not dropped a record. strace had died half way through the
step with its known `PTRACE_LISTEN: Input/output error` race, and
`--kill-on-exit` took the step with it. Reproduced once in 480 loaded runs:
16 lines, 15 reports, every notification the supervisor received had a line,
and the last line, for the exec in flight, was `timeout`.

- **No production change.** Any strace stderr already makes the step unclean,
  so such a step is not recorded.
- **The test judges exec by exec.** Each probe prints `try=<k>` before its
  exec. `judgeThreadSwap` requires, for every try that ran, exactly one line
  from the probe's own thread group, a report of the inode that ran, and that
  a `confirmed` line names that inode.
- **A cut-short run is judged too**, and only when strace's stderr is exactly
  that race. Its last try may have no report and then at most one line. The
  step is then run again, three times in all at most (the bound the other
  real-strace tests use), so that all 30 tries are judged.
- **Negative controls.** `TestJudgeThreadSwap` plants a missing line, a doubled
  line, a wrong inode, a failed execve and a line from another thread group.
