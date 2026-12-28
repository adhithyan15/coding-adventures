## Unreleased — the BUILD installs its file: dependencies (#24104)

- **Build:** `BUILD` is now a shell script instead of the Starlark `ts_library`
  rule, which ran `npm ci` in this package only. It installs the `file:`
  closure leaf to root first: `test-bootstrap` (built), `sir-runtime-exceptions`,
  `sir-runtime-pairs` and `sir-runtime-core`.
  It then installs this package, type-checks it and runs the tests with
  coverage. A clean checkout no longer depends on another package's BUILD
  having run.
