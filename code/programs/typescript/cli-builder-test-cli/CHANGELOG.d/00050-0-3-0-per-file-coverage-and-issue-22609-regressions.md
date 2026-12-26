## 0.3.0 - per-file coverage and regressions for issue #22609

- The coverage guard holds every package source file to 95 % lines and 95 %
  branches, with negative-control tests of its own.
- `tests/wrong-results.test.ts` covers each "Wrong results" item of #22609.
- Two tests that expected an empty string to coerce to 0 now expect
  `invalid_value`.
