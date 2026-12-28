## 0.1.0: ambiguity-check budgets and fail-closed fixes

- The VM run that confirms a witness draws on the check's step budget, so it
  can no longer run unbounded; running out is "not analysed" (CWE-400).
- The search charges outer-loop iterations that have nothing to pair with.
- New budget `max_ambiguity_check_bytes` (64 MiB): the states, visited keys,
  closures and confirmation paths the check keeps are charged before they are
  allocated, and the tables grow with `try_reserve` (CWE-770). Visited states
  and closures moved from B-trees to hash tables with a fixed hasher.
- `compile` matches the ambiguity policy exhaustively, so a new policy cannot
  compile an ambiguous pattern by default.
- The ambiguity negative controls panic on a checker error instead of counting
  it as a caught mutant.
