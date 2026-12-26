## Unreleased - the requires graph is built by index

### Changed

- `src/flag-graph.ts` builds the "requires" graph of a scope with flag i as
  node `f<i>`, never the flag's id, and sizes the graph's limits to the
  scope. Both the spec loader's cycle check and the flag validator use it.
  A scope larger than the graph library can hold is refused as a
  `SpecLimitError` (`maxFlagsPerScope`), not as a library error. Missing
  requirements are reported in declaration order.
