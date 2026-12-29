## Close the fail-open exit statuses (#23735)

- A test run exits 0 only when every file completed at least one test. Empty
  files, skip- or todo-only files and early `process.exit` /
  `process.reallyExit` now exit 1, also under `--sabotage never-pass`. A second
  `node:test` reporter (`src/verdict.ts`) reads the per-file summaries.
- `host-test-run` gains the error `NOT_RUN` (HRUN-009); the mirror follows.
- `--filter` / `-f` is a usage error: it took a file name as its value.
- `--help` / `--version` beside any other argument is a usage error.
- A failed write to stdout or stderr exits 1 without a stack trace.
