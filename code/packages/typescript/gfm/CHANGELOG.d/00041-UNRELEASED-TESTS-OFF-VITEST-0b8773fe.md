## Unreleased - tests off vitest, hostile input

- Added CWE-labelled tests for script URLs and attribute injection (CWE-79),
  long hostile runs (CWE-400, CWE-1333) and character references (CWE-20).
- Known gaps in the underlying parser, not fixed here: about 20,000 nested
  `>` or `- ` markers throw `RangeError` (stack overflow, CWE-674), the nested
  list case takes over 10 seconds first, and 20,000 repetitions of `[a](` do not
  finish within 30 seconds (CWE-1333/400).

### Changed

- Tests run on Node's built-in test runner through
  `@coding-adventures/test-bootstrap`; `vitest` and `@vitest/coverage-v8` are
  gone. All 694 cases are kept; `src/` is gated at 95% of lines and of branches.

