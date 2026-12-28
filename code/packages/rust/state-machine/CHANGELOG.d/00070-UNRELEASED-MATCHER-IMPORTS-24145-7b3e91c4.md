## Unreleased matchers on recognition machines (#24145)

### Security

- `DFA::from_definition`, `NFA::from_definition` and
  `PushdownAutomaton::from_definition` refuse a transition that carries a
  `matcher`. It was ignored, so an NFA or PDA edge with a `matcher` and no `on`
  became an epsilon move.
