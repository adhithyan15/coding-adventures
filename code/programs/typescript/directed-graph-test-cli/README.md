# directed-graph-test-cli

The tests of [`@coding-adventures/directed-graph`](../../../packages/typescript/directed-graph),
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

The run fails unless **each file** of the package's own `src/` reaches 95 %
line **and** 95 % branch coverage.

The same run writes `lcov.info`. A release of the package runs this
program's `BUILD` in `publish.yml` and passes that file to the release gate.

## How it fits together

| File | What it does |
|---|---|
| `tests/` | the tests; they import `@coding-adventures/directed-graph/src/...` |
| `hooks/resolve-ts.mjs` | lets Node follow a `.js` import to the `.ts` source |
| `hooks/load-package.mjs` | loads the package entry point, so an untested module is still counted |
| `hooks/coverage-guard.mjs` | fails the run if any listed source file is missing from the coverage report, or is below 95 % |
| `hooks/refuse-coverage-directives.mjs` | fails the run if a source of the package holds a `node:coverage` comment, which would hide code from the figures |
| `tests/coverage-guard.test.ts` | shows that both gates can fail |
| `tests/graph-model.ts` | generated graphs (operation lists replayed on a fresh graph) and a brute-force reference model |
| `tests/contract-examples.test.ts` | reads `code/specs/contracts/directed-graph/directed-graph.warrant` and runs all 98 of its examples against the package |
| `tests/contract-rules.test.ts` | every branch of the contract's rules (limits, names, properties, error codes, order), each refusal checked to change nothing |
| `tests/property.test.ts` | all twenty of the contract's claims, each on 400 generated graphs (VER31d F5a) |
| `tests/fuzz.test.ts` | coverage-guided fuzzing of operation sequences over hostile names; any error without a contract code is a crash (VER31d F5b) |
| `tests/sat-order.test.ts` | a SAT solver as an independent judge of whether a graph has an order (VER31d F5d) |

The guard exists because Node treats a coverage report that matched no files as
100 %, and leaves a file nothing imports out of the report altogether. The guard
reads the package's hand-written source list (`"files"` in its `tsconfig.json`)
and requires every entry in the report. The package's `BUILD` checks that list
against `src/`.

The list is interim: the package's Kiln change-log declarations take it over
when the package joins Kiln (KILN22 slice 2 onward), with tombstones for removed
files.

## Limits

- The gate is per file. A small uncovered function in a well-covered file can
  stay under the 5 % allowance.

Warrant contract: pending (`code/specs/contracts/directed-graph/`).
