# Go graph non-finite `Edges()` verification

**Status:** staged local candidate, independent review pending. No hosted CI,
pull request, merge, or publication is claimed.

## Contract and source

The contract is in [the bitwise ordering profile](DS-GRAPH-GO-EDGES-NONFINITE-ORDER.md).
This candidate builds on the reviewed finite parity branch
`codex/go-edges-parity-current-main@e55011cb2a165ec9d1763cd117c9ee80ee03beff`.
The observed main ref was `c8d8a773fb3a1a32adb26424cd08a1e156069461`;
it had no additional changes under the Go graph package since the finite
parity branch's base. The changed `graph.go` Git blob for the checks below is
`37314e7ccc194854087fc8cc9c664c43b115e1eb`; the new test blob is
`b106d315124eaa2831e74afc9d3d0d8e82c3940d`.

## Bounded local evidence

- Task-local Go 1.26.1 (`linux/amd64`) passed `go vet ./...`, `go build ./...`,
  and `go test -race ./... -cover` with 95.8% statement coverage.
- The independent plain-slice oracle compares sign halves and raw bits directly,
  without using the implementation's key transform. Ten nonzero patterns
  cover both NaN signs and two payloads each, both infinities, and finite
  values. All 1,000 three-edge assignments ran under six edge insertion orders,
  two node orders, and both representations: 24,000 graph instances. Each
  compares exact endpoints and `Float64bits` twice and checks stored weights
  afterward. The separate comparator check covers `-0` before `+0`; public
  mutations normalize both zeros to one, so this is not a stored-zero test.
- Nine pre-existing Go fuzz targets passed at least 300 executions each. New
  `FuzzEdgesNonfiniteParity` passed exactly 20,000 executions. Its byte input
  is capped at 64 bytes and is replayable by the standard Go fuzz corpus.
- A separate external Go module imported the public package and checked exact
  endpoint order and weight bits, including positive/negative NaN payloads and
  equal-NaN endpoint ties, under both representations.
- A negative control temporarily restored the old float-comparison comparator.
  The focused `TestEdgesNonfiniteBitOrder` failed on a same-NaN endpoint tie;
  the checked `graph.go` blob was restored afterward.

These checks cover bounded examples and fuzz inputs. The bit transform is
simple enough to inspect directly; SAT/SMT was not applied, and neither a
global proof nor hosted CI is claimed.
