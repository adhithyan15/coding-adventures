### state-machine contract: record the fixed wrong answers

- `state-machine.warrant` now says that only reachable states make a DFA partial
  for minimisation, and that a PDA lane which proves its end-of-input moves never
  end may report `EPSILON_LIMIT_EXCEEDED` at once. The contract README marks
  divergences B1 to B8 fixed in `typescript/state-machine` (issue #22603).
