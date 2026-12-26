## Unreleased - bounded reads after git exits (#22422)

- `capture` no longer waits without a bound for git's output once git has
  exited. A process git started, such as a hook or a helper, can inherit
  the pipes and hold them open after git exits. Before, `out_reader.value`
  then waited until that process closed them, which could block the build
  tool indefinitely.
- Both paths, the normal exit and the timeout kill, now go through
  `finish`. It waits at most `READ_GRACE_SECONDS` (1 s) per pipe, then
  closes the pipe and reports the read as unfinished.
- An unfinished read fails closed. The result has `ok: false`,
  `timed_out: true` and empty stdout, and its stderr says why. A cut-short
  diff would otherwise read as "nothing changed". Callers already treat
  `timed_out` as final and do not retry it.
- `finish` replaces `drain`, and also says whether the read reached the
  end.
- The security review of #22398 found this.
- Tests:
  - a fake git that leaves a child holding its pipes now fails closed in
    about a second; with the old reads it waited the child's full 20 s,
    which is the negative control;
  - a control fake git that closes its pipes still succeeds with all of
    its output.
  The held-pipe test records its child's pid and kills it afterwards, so
  no stray process outlives the test.

