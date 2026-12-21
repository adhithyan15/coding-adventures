# The testdata tools no longer use fmt

The two Go programs under `testdata` no longer use `fmt` (KILN18 §3.5.1,
issue #21842), and their entries leave `fmtBaseline`. After #22316 (policyfix)
the baseline drops from 1,494 references in 16 directories to 1,488 in 14.

- `testdata/declared-package-tool` (2 references): `fmt.Errorf("stage %s: %w")`
  becomes a `stageError` type whose text is the same and whose `Unwrap`
  keeps the cause. The final `fmt.Fprintln` becomes
  `os.Stderr.WriteString` with the same bytes. Its messages are constants at
  the top of `main.go`, not in a `messages.go`, because
  `kiln-declared-package.yml` copies that one file alone into its
  negative-control repository. A new test checks the error's text and that
  `errors.Is` still reaches the cause.
- `internal/legacy/testdata/verify_export` (4 references): the usage line,
  the package key and the failure text are written with
  `os.Stdout`/`os.Stderr.WriteString`, with the same bytes and exit codes as
  before. A failed write of the key to stdout now exits 1 instead of being
  ignored. Its messages stay in `main.go` too, because the build tool's
  `board_vm_bluetooth_inputs_test.go` runs it as `go run .../main.go`. That
  test passes, and fails as expected when the program looks for the wrong
  package.
