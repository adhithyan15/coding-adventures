---
category: Testing & coverage
---

# node --test-timeout caps whole files, not just tests

### What went wrong

Nine packages moved off vitest with `node --test --test-timeout=120000`. On
Node 22.23.5 that limit applies to each test file as a whole as well as to each
test: a file holding one 10 s test is cancelled under `--test-timeout=1500`.
One Windows integration file had a 180 s copy budget and a 240 s test timeout,
added after a real runner failure (#17972), and could never have used them.

### What to do

Set the flag above the largest sum of per-test budgets in any one file, or leave
it off. A vitest per-test default does not translate into this flag.
`forme-sandbox-windows/tests/budgets.test.ts` checks the sum on every platform.

A second trap in the same scripts: `--test-coverage-include` filters the files
Node loaded and does not add the ones it never loaded. A test that imports every
source file is what makes an untested new file count.
