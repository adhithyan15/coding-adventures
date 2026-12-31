# TypeScript graph coverage on live main

## Result

**PASS LOCAL — prior coverage-95 target is already met on live main.** Exact
source is repository `main@5d72e5a554181516adb528699168dd80f05d49ec` (2026-12-28,
#23919), in isolated clone `/dev/shm/ts-coverage95-live`. The earlier queued
coverage-95 candidate is stale; this receipt does not claim its tree or results.

## Package gates

The exact package command `TMPDIR=/dev/shm/ts-coverage95-tmp bash BUILD` passed:
TypeScript build and coverage test suite, 133/133 tests across 13 suites, zero
failures. Node 24.22.3 reported 98.53% lines, 96.28% branches, and 100% functions
for the graph-owned emitted source. Per file: `algorithms.js` 97.31% lines /
94.17% branches / 100% functions; `graph.js` 99.48% / 97.97% / 100%;
`index.js` 100% / 100% / 100%. The official whole-package thresholds (95% lines
and branches) pass. Coverage scope verifies source maps for exactly these three
files and excludes tests and linked dependencies.

The first invocation without `TMPDIR` ran all 133 tests but Node could not
create `/tmp/node-coverage-*` because the overlay was full. Rerunning with the
temporary directory on `/dev/shm` collected coverage successfully. No source
or test changes were needed. No uncovered branch was identified as an
independent contract defect; adding tests solely to raise already-passing
coverage was not warranted.

## Installed consumer

Packed graph and disjoint-set artifacts were installed from local tarballs into
an isolated `/dev/shm` consumer. Strict TypeScript NodeNext compilation used
`skipLibCheck: false`, then the consumer ran against installed `Graph`, `bfs`,
`shortestPath`, and `minimumSpanningTree`. `import.meta.resolve` resolved both
packages under the consumer's `node_modules`. Tarball SHA-256 values:

- graph: `9b2f0e215973fe2c723d55e75f3cfc3182a32311c5e1566a1e5c3e185d2e2e6e`
- disjoint-set: `c9f5a7ac02a701c3d384959ae79276897abd34eefbd105a77dff9a7416f982ff`

## Limits and next action

This is local build, coverage, and installed-consumer evidence. It makes no
SAT/SMT or general correctness claim; SAT is not applicable to this coverage
accounting item. This local coverage evidence is carried in PR #23953; hosted
workflow state is tracked separately on that PR. This receipt makes no hosted
CI-pass, merge, or registry-publication claim. Keep the older coverage-95
receipt as history, but mark its target superseded by the current-main evidence
above. Reprioritize the next graph item after independent review.
