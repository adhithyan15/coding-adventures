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
  log is unchanged. No production caller sets them: the one production parse
  runs in the classify child, whose environment never carries the variable.
- `TestTraceReadsNoAmbientProcessState` fails on `os.Getenv`, `os.LookupEnv`,
  `os.Environ`, `os.ExpandEnv`, `os.Stdin`, `os.Stdout` or `os.Stderr` in a
  non-test file of the package.
- Tests: `TestCrossCheckIsTheOption` sets `KILN_TRACE_DIFF=1` and shows that
  only the option runs the oracle. `TestMismatchGoesToTheInjectedLog` checks
  the injected writer. The `Diagnose` tests pass `window` instead of calling
  `t.Setenv`.
- Negative controls, all caught: falling back to `os.Stderr` for a nil log
  fails the guard; dropping the `CrossCheck` branch in `ParseOptions` fails
  `TestCrossCheckIsTheOption`.
- KILN04 gains an "Injected switches" paragraph.
