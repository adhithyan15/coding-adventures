# internal/trace takes its debugging switches from its callers

`internal/trace` no longer reads `KILN_TRACE_DIFF` or writes to standard error
(#22392, CLAUDE.md rules 16 and 17).

- `trace.Options` gains `CrossCheck bool`, which runs both readers in
  `ParseOptions` and panics on a mismatch, and `DiffLog io.Writer`, where the
  mismatch and its sanitised window are written first. A nil `DiffLog`
  prints nothing.
- `trace.Diagnose` gains a third argument, `window`, in place of the
  environment check.
- The `init` that turned the cross-check on from the environment is gone. The
  package's own tests still set the unexported `crossCheck` hook.
- The kiln-sandbox tests read `KILN_TRACE_DIFF` at their boundary
  (`traceDiff` and `crossCheckEnabled`) and pass the switches in, so the CI
  log is unchanged. Every in-process parse of a real trace in those tests is
  still cross-checked. That includes the probe subtests, which parse inside
  `internal/record`, through the new `record.ProbeInput.TraceOptions` seam
  (nil in production).
- No production process is started with the variable: the record children's
  environments are sealed without it, and `prepare` and `census` run without
  it. So production behaviour is unchanged.
- `TestTraceReadsNoAmbientProcessState` fails on any ambient use in a non-test
  file of the package, through `ambientUses`. That covers `os`'s and
  `syscall`'s environment and standard-stream names, a dot import of either,
  `log`, `fmt.Print*`, `print` and `println`, and literal paths to a standard
  stream or `/proc/self/environ`. `TestTheAmbientGuardCatchesEachRoute` runs
  the real checker on a bad source for each route, and on a clean one.
- `TestNoProductionCodeSetsTraceDebugSwitches` fails if non-test code sets
  `CrossCheck` or `DiffLog` on a `trace.Options`, or sets the probe seam.
  `TestTheTraceSwitchGuardCatchesEachRoute` checks that it flags each route
  and does not confuse the census's own `CrossCheck` field.
- Tests: `TestCrossCheckIsTheOption` sets `KILN_TRACE_DIFF=1` and shows that
  only the option runs the oracle. `TestMismatchGoesToTheInjectedLog` checks
  the injected writer. The `Diagnose` tests pass `window` instead of calling
  `t.Setenv`.
- Negative controls, all caught: falling back to `os.Stderr` for a nil log
  fails the guard; dropping the `CrossCheck` branch in `ParseOptions` fails
  `TestCrossCheckIsTheOption`; a production `trace.Options{CrossCheck: true}`
  in `internal/record` fails the switch guard.
- KILN04 gains an "Injected switches" paragraph.
