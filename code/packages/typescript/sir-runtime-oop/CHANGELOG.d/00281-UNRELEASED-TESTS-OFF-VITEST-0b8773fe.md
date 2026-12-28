## Unreleased - tests off vitest, hostile input

### Security

- `flatten` no longer overflows the stack on deep or large arrays; a
  self-containing array raises `ArgumentError`, as in Ruby (CWE-674).
- `flat_map` handles large block results (CWE-400).
- `ljust`, `rjust` and `center` with a huge width exhausted the heap even
  though the width was clamped; padding is now built with `repeat` (CWE-770).

### Changed: test runner

- Tests run on Node's built-in test runner through
  `@coding-adventures/test-bootstrap`; `vitest` and `@vitest/coverage-v8` are
  gone. Coverage is gated at 95% of lines and of branches, and each test is
  bounded by `--test-timeout=120000`.
- `BUILD` is now a plain shell script (it was a Starlark `ts_library` rule), so
  that it can build `test-bootstrap` before using it, as `BUILD_windows` does.
- Added tests for catalog edge branches (131 tests, up from 121), raising
  branch coverage from about 91% to 97%.

