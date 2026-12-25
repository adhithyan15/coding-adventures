## Unreleased - minimize is minimal for partial DFAs

- A missing rule and a rule into a trap state no longer tell two states apart:
  a partial DFA is completed with a private dead state, refined, and trimmed.
  Trap states of a partial input are dropped, so a later run there now reports
  "No transition" instead of sitting in the trap; `accepts` is unchanged. A
  complete input stays complete.
- The comments no longer call the algorithm Hopcroft's: it is Moore's
  partition refinement.
