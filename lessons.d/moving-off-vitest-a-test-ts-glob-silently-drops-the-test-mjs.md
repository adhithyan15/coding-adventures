---
category: Testing & coverage
---

# Moving off vitest, a *.test.ts glob silently drops the .test.mjs files vitest used to run

### What went wrong

`forme-cli` and `forme-shell-desktop` moved from vitest to `node --test` with
`tests/*.test.ts`. Vitest had also been running `tests/bootstrap.test.mjs` and
`tests/sea-node.test.mjs`. Both runs were green; eight tests had simply stopped
running. Only a before/after test count showed it (81 to 76, 49 to 46).

### What to do

List every test file the old runner matched (`git ls-files '<pkg>/tests/*'`),
not only `*.test.ts`, put each pattern in the script, and compare the test
count with the baseline before calling the move done.
