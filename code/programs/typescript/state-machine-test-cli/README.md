# state-machine-test-cli

The tests of [`@coding-adventures/state-machine`](../../../packages/typescript/state-machine),
run from outside the package.

## Why the tests live here

The planned test runner CLI depends on `cli-builder`, which depends on
`directed-graph` and `state-machine`. A runner must never be the thing that
tests its own dependencies: if one of them broke, the runner could break with
it and report a pass. So this program depends only on the package under test
and on the dependency-free `test-bootstrap` library, and lets Node's own
`node --test` do the running. It deliberately does **not** use `cli-builder`
or `test-bootstrap-cli`.

## Running

The `BUILD` file installs the dependency chain leaf-to-root, type-checks the
tests, and runs them:

```bash
npm test   # after the installs in BUILD
```

The run fails unless the package's own `src/` reaches 95 % line **and** 95 %
branch coverage, in total (Node's thresholds) and in every single file (the
coverage guard).

The same run writes `lcov.info`. A release of the package runs this
program's `BUILD` in `publish.yml` and passes that file to the release gate.

## How it fits together

| File | What it does |
|---|---|
| `tests/` | the tests; they import `@coding-adventures/state-machine/src/...` |
| `hooks/resolve-ts.mjs` | lets Node follow a `.js` import to the `.ts` source |
| `hooks/load-package.mjs` | loads the package entry point, so an untested module is still counted |
| `hooks/coverage-guard.mjs` | fails the run if any listed source file is missing from the coverage report, or is under 95 % |

The guard exists because Node treats a coverage report that matched no files as
100 %, and leaves a file nothing imports out of the report altogether. The guard
reads the package's hand-written source list (`"files"` in its `tsconfig.json`)
and requires every entry in the report. The package's `BUILD` checks that list
against `src/`.

The list is interim: the package's Kiln change-log declarations take it over
when the package joins Kiln (KILN22 slice 2 onward), with tombstones for removed
files.

## Limits

- The gate is on lines and branches, per file. A small uncovered function in a
  well-covered file can stay under the 5 % allowance.

Warrant contract: pending (`code/specs/contracts/state-machine/`).
