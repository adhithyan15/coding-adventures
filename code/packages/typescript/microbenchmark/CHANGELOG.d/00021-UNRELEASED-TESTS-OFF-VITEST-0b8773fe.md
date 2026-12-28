## Unreleased - tests off vitest, hostile input

- Tests run on Node's built-in test runner through
  `@coding-adventures/test-bootstrap`; `vitest` and `@vitest/coverage-v8` are
  gone. Coverage is gated at 95% of lines and of branches (it was about 90% and
  84%, gated at 80% of lines). New tests run the command from source and cover
  the refusals of `collect`, `analyze` and `replayReport` (22 tests, up from 14).
- **Breaking:** `collect` requires `config` and `clock`; `runArrayBenchmark`
  takes a host, and the command is `main(invocation, host)`. The process is
  wired in only at the entry point.
- `tests/cwe.test.ts` injects faulty clocks, environments, outputs and
  workloads and hostile replay input (CWE-20, 190, 502, 674, 703, 770, 1321).

