## Unreleased - tests off vitest, hostile input

### Security

- Array repetition (`[x] * n`) is refused past 10,000,000 elements; it used to
  build until the process ran out of memory (CWE-770).
- Added CWE-labelled tests for repetition and for program-chosen names
  (CWE-94, CWE-1321), and fault tests for the injected output streams.

### Changed: test runner

- Tests run on Node's built-in test runner through
  `@coding-adventures/test-bootstrap`; `vitest` and `@vitest/coverage-v8` are
  gone. Coverage is gated at 95% of lines and of branches, and each test is
  bounded by `--test-timeout=120000`.
- `BUILD` is now a plain shell script (it was a Starlark `ts_library` rule), so
  that it can build `test-bootstrap` before using it, as `BUILD_windows` does.
- `setOutputStreams` injects the sinks that `write` (and `__sys_write__`) use,
  through the narrow `OutputStreams` / `TextSink` interfaces. The starting
  streams are still the process ones, so emitted programs are unaffected. Tests
  record into fakes instead of patching `process.stdout.write`. This is a
  hand-written bridge for D21 `stdout.write`, recorded as a generation gap in
  `required_capabilities.json`.

