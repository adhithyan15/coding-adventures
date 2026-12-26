## Unreleased - flag-graph tests run under the directed-graph test kit

### Changed

- `tests/flag-graph.test.ts` registers its tests with the directed-graph test kit's
  `shimTest` and hands `kit.graph` to `buildFlagGraph`, `FlagValidator` and
  `SpecLoader`. Each test runs under 8 mandatory and 3 random schedules in which error text,
  extra error fields, error display and step-meter counts differ; all pass. One plain test
  checks the production default, the real graph.
- `@coding-adventures/directed-graph-test-kit` is a dev dependency, and `BUILD` and
  `BUILD_windows` install it after `cli-builder` (its own dependencies, test-bootstrap and
  directed-graph, are installed earlier in the chain).

- An inherited or non-function `graphFactory` cannot choose the graph.
