### explain decides by the ambiguity of a backtracking NFA

- The heuristic path counting is replaced by the standard ambiguity criteria
  over a backtracking NFA: exponential from two paths from a state back to
  itself, polynomial from chains of loop pairs, rescans from a retry state.
- Each dialect's empty-iteration rule is modelled, so `x+` over a part that
  can match nothing is no longer called clean. Exponential patterns are no
  longer understated, and some linear ones are no longer flagged.
- A degree counts loops that are not adjacent and, for a search, its rescans.
  Counts are written out, so a degree is exact unless a budget ran out
  ("at least").
- Assertions and empty groups count in the length of an attempt.
- `Probe` requires `Sync`, so `Options` is `Send + Sync`.
- The Node and PCRE2 differentials check the exit status and a floor on the
  texts compared; an oracle answering one word a line now fails.
