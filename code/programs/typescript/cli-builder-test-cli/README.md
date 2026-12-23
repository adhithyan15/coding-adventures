# cli-builder-test-cli

The tests of [`@coding-adventures/cli-builder`](../../../packages/typescript/cli-builder),
run from outside the package.

## Why the tests live here

The planned test runner CLI depends on `cli-builder`. A runner must never be
the thing that tests its own dependencies: if one of them broke, the runner
could break with it and report a pass. So this program depends only on the
package under test and on the dependency-free `test-bootstrap` library, and
lets Node's own `node --test` do the running. It deliberately does **not** run
through `cli-builder` or `test-bootstrap-cli`.

## Running

The `BUILD` file installs the dependency chain leaf-to-root, type-checks the
tests, and runs them:

```bash
npm test   # after the installs in BUILD
```

The run fails unless the package's own `src/` reaches 95 % line **and** 95 %
branch coverage.

The same run writes `lcov.info`. A release of the package runs this
program's `BUILD` in `publish.yml` and passes that file to the release gate.

## How it fits together

| File | What it does |
|---|---|
| `tests/fixtures/` | committed spec files for the file-based tests, so nothing is written |
| `tests/` | the tests; they import `@coding-adventures/cli-builder/src/...` |
| `hooks/resolve-ts.mjs` | lets Node follow a `.js` import to the `.ts` source |
| `hooks/load-package.mjs` | loads the package entry point, so an untested module is still counted |
| `hooks/coverage-guard.mjs` | fails the run if any source file on disk is missing from the coverage report |

The guard exists because Node treats a coverage report that matched no files as
100 %, and leaves a file nothing imports out of the report altogether. The guard
lists the package's `src/` on disk, so a new source file is checked without
anyone editing a list. `types.ts` is excluded there, with the reason, because it only declares types.

## Limits

- The gate is on line and branch totals. A small uncovered function in a
  well-covered package can stay under the 5 % allowance.

Warrant contract: pending (`code/specs/contracts/cli-builder/`).
