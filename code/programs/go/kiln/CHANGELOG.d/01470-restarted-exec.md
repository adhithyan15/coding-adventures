# An exec the kernel restarted is no longer refused (KILN04 D52)

Found while fixing #22697. Under load, `TestSandboxExecNotifyRealStrace` was
refused `trace-incomplete:result` at the init's exec of the step. The init is a
Go program, and its runtime's preemption SIGURG interrupted the exec while the
exec was waiting for the exec listener. strace printed the attempt as
`= ? ERESTARTSYS`, then the signal, then the same `execve` again. On kernel
6.18 with strace 6.8 and four CPUs busy, it reproduced at run 43 of one loaded
`-count` series and again in a second series.

- **The spec was wrong, and is corrected.** KILN04 D48 said that with
  `SECCOMP_FILTER_FLAG_WAIT_KILLABLE_RECV` there is "no `ERESTARTSYS` in the
  trace". `kernel/seccomp.c` (v6.18) waits killably only once the supervisor has
  received the notification. Before that, any signal ends the wait with
  `-ERESTARTSYS` and the call is skipped; the supervisor never sees that
  notification. The recorded run had handed over the killable listener (`K`)
  and was still interrupted. The step 4 text's `ERESTARTNOINTR` for the drop
  path is also corrected to `ERESTARTSYS`.
- **New parser rule (D52).** An `execve` or `execveat` whose result is exactly
  `? ERESTARTSYS` makes no event. The pid's next call must then be the
  byte-identical restart. Anything else is refused `result` at the attempt:
  another call, an exit, or the start of `exit_group`. The restart is judged
  like any exec, with its interval (`Event.StartLine` and the D46 cwd-race
  check) widened to the first attempt's start. Chains of interruptions keep
  the earliest start. `Trace.RestartedExecs` counts the dropped attempts.
- **Exec heads.** The pairing counts exec events, and an attempt is not one.
  An attempt the supervisor did see can only add a line, so the pid is then
  refused `exechead-pair`, as before.
- **Still refused:** `ERESTARTSYS` on any other call, and other `ERESTART*`
  names, a bare `?` or `<unavailable>` on an exec.
- **`kiln:recorder` 22 to 24** (23 is D51, #22742; whichever lands second
  renumbers). The accept set grows, so every weak key changes.
- **Tests, no load needed.** `internal/trace/d52_test.go` covers accepted
  shapes, the init window, the widened interval (a sharer's `chdir` between the
  attempt and the restart is a `cwd-race`), and refused neighbours. It also
  parses the failing run's own trace (`testdata/exec-restart-sigurg.strace`)
  with both readers, and uses that trace's bytes for negative controls. Three
  mutants were checked by hand and each is caught: no rule, no restart
  requirement, no widening.
