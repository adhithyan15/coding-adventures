# policyfix: off fmt, onto go/diagnostics

`internal/policyfix` is the first Kiln directory moved off `fmt` (KILN18
§3.5.1, KILN20, issue #21842). Its one use, the `fmt.Sprintf` that built
the panic message, is gone. Kiln's `go.mod` now requires the in-repo
`go/diagnostics` module through a `replace`, as it does its other in-repo
modules.

- `Lists` panics with an `*Error` (`diagnostics.Error[policyfix.Problem]`)
  instead of a string. Its `Problem` names the step that failed:
  `ProblemNoSourceTree`, `ProblemToolchainsUnreadable`,
  `ProblemToolchainsInvalid`, `ProblemHostRootsUnreadable` or
  `ProblemHostRootsInvalid`. The os or parser error is kept as the cause
  (`errors.Is`/`errors.As`), and the file's path is a `path` field.
- The panic text is the catalog sentence for the problem
  (`messages.go`). It no longer contains the path that was tried or the
  cause's text. Nothing in the repository matched on the old text, and
  every caller (`record_step_policy_test.go`,
  `internal/record/prepare_unix_test.go`,
  `internal/record/prepare_p13_unix_test.go`) uses only the returned
  lists, so none changes.
- The reading moved into `load(dir)`, which returns the error, and
  `mustLoad(dir)`, which panics with it, so tests can reach each failure.
- New tests: each failure's problem, cause, field and text; the panic
  value; the catalog and codes; and the KILN19 §5 guards (an import
  allowlist without `fmt`, and no sentence outside `messages.go` and
  `tokens.go`) through `go/diagnostics/guard`.

The fmt ratchet's baseline (PR #22270) lists `internal/policyfix` at 1.
Whichever of the two changes lands second removes that line.
