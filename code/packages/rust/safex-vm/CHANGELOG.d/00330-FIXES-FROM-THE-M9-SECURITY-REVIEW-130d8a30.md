### Fixes from the M9 security review

- A size past its type is over a maximal limit (`SFX-LIM-004`, not
  `SFX-INT-001` after gigabytes of lowering); every other
  saturate-then-compare against a caller limit is checked too.
- A spent generation work meter refuses a charge of nothing.
- The meters' Kani harnesses start from any count within the limit, so the
  spent-budget case is reachable.
- New fuzz target `budgets`: a breach is that budget's typed error.
- The z3 cross-check has a weakened encoding as a negative control, and solver
  timeouts that fail it.
- `trace` is no longer on in every test build: `BUILD` also runs the unit
  tests without it, and `fuzz_targets` requires `--features trace`.
- SAFEX21 §12: memory and program-validator rows no longer claim `fuzzed`;
  the long campaigns ran again with overflow checks and debug assertions.
