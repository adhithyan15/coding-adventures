## Unreleased - the graph sees state indexes, not names

### Changed

- The DFA's reachability graph names state i `s<i>` instead of using the
  state's name, and its limits are set to `MAX_STATES` nodes and
  `MAX_STATES x MAX_SYMBOLS` edges. The contract-conforming directed-graph
  refuses control characters and over-long names, which state names may
  hold. `reachableStates()` returns states in the order they were given.
- The NFA and modal machine no longer build a labeled graph: nothing read
  it, and the empty-string epsilon label is no longer a valid graph label.
- The DFA constructor copies its states, alphabet, transitions, accepting
  states and actions once, first, and validates and stores those copies. It
  used to validate one pass over the caller's collections and build its graph
  from another, so a Map subclass that yielded an extra transition later got
  an unchecked one through, surfacing as a graph-library error instead of a
  StateMachineError (CWE-367).
- Each copy is bounded: reading stops one item past the state, symbol or
  transition limit, so an endless or enormous iterable is refused with the
  limit's error instead of being read until memory runs out.
- Transition keys and targets must be strings (`INVALID_NAME`): an object
  key could answer `split()` differently when validated and when stored.
