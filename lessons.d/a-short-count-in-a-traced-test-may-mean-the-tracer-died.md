---
category: Testing & coverage
---

# A short count in a traced test may mean the tracer died, so read its stderr and last line before suspecting dropped records

A Kiln test ran 30 execs under strace and once saw "25 lines and 24 reports,
want 30 each" (issue #22444). It looked like dropped audit records or failed
execs. The issue kept only those counts. The failure was reproduced with the
same shape; the original failure is inferred to be the same race.

In the reproduction it was neither: strace had exited 1 with its known
`ptrace(PTRACE_LISTEN,...): Input/output error` race, and `--kill-on-exit` had
killed the step, so the later execs never started.

The tells in the reproduction's log:

- strace's own stderr, which is kept apart from the step's;
- the step's non-zero exit;
- one more record than reports, the last one `timeout` (the exec in flight);
- the supervisor's `Notified` equal to its `Lines`, with `Dropped:0`.

What to do:

- Before comparing counts, check the exit status of the step and of the tracer.
- Make each iteration print its number before it acts, and judge iteration by
  iteration, so a short run can still be checked for what did happen.
- Reproduce with many copies of the compiled test binary (`go test -c`) running
  at once; one copy under `yes > /dev/null` did not show it in 38 runs.
