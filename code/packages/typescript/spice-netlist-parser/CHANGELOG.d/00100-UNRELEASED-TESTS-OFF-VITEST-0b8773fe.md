## Unreleased - tests off vitest, hostile input

### Security

- `.dc`, `.tran`, `.ac` and `.noise` cards are refused when they ask for more
  than 1,000,000 points, or (`.dc`, `.step`) use a step too small to advance.
  They previously ran until the process was killed or out of memory
  (CWE-400, CWE-835).
- `.step` is limited to 10,000 values and 10,000 combined runs (CWE-770).
- Subcircuit expansion is limited to 100 levels and 100,000 instances, and no
  longer overflows the stack on large expansions (CWE-776, CWE-674).
- `.model` parameter parsing is linear; a long name with no `=` took quadratic
  time (CWE-1333).

### Changed

- Tests run on Node's built-in test runner through
  `@coding-adventures/test-bootstrap`; `vitest` and `@vitest/coverage-v8` are
  gone. Coverage is now gated by `BUILD` at 95% of lines and of branches (it was
  measured at about 88% and 90%, and `BUILD` did not check it). New tests cover
  the parser's refusals, `.measure` over sweeps and the command-line entry
  (732 tests, up from 672).
- `main` in `src/cli.ts` takes a `CliIo` (read a file, read standard input,
  write output and errors); the process is wired in only when the file is run as
  a program. Recorded in `required_capabilities.json` as a hand-written bridge.

