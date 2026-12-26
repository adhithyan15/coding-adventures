## Unreleased - the graph sees state indexes, not names

### Changed

- The DFA's reachability graph names state i `s<i>` instead of using the
  state's name, and its limits are set to `MAX_STATES` nodes and
  `MAX_STATES x MAX_SYMBOLS` edges. The contract-conforming directed-graph
  refuses control characters and over-long names, which state names may
  hold. `reachableStates()` returns states in the order they were given.
- The NFA and modal machine no longer build a labeled graph: nothing read
  it, and the empty-string epsilon label is no longer a valid graph label.
