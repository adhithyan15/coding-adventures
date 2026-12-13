### Run the test suite one file at a time on macOS

- `vitest.config.ts` sets `maxWorkers: 1` on macOS as well as Windows. The
  `macos-latest` runner has 7 GB of RAM; more than one corpus-wide worker, each allowed
  4 GB, plus the parent holding the `globalSetup` corpus, made it page. On
  #21106 the package took 3,042 s on macOS against 929 s on Ubuntu, and
  corpus walks overran their unchanged 30 s and 120 s budgets.
- No test, assertion, timeout or coverage threshold changes; only the
  schedule does.
