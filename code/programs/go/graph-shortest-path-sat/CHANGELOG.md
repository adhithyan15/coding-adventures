# Changelog

## Unreleased

- The BUILD fuzz passes are bounded by executions, not by a clock (#22702):
  `FuzzPositionalSATAgainstOracle` 40000x. Under Go 1.26.1 a `-fuzztime`
  duration that expires can fail the run with `context deadline exceeded` and
  no failing input. A failing input still fails the build.
- Add a standalone Go test harness that uses an independently encoded
  positional CNF and the native SAT solver to check shortest-path behavior over
  all 17,832 bounded graph/layout/ordered-endpoint cases. SAT models are
  replayed against the source topology, and deliberate higher-cost claims serve
  as witness-producing negative controls. The published graph module gains no
  SAT dependency.
- Add a native bounded fuzz target for query-byte mapping, both graph
  representations, `ShortestPath` result checks, strict cost bounds, SAT status,
  and model replay; Unix and Windows BUILD fronts run a five-second single-worker
  fuzz smoke.
