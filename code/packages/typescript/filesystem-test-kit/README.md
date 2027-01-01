# `@coding-adventures/filesystem-test-kit`

Two-sided verification test kit for `code/specs/contracts/filesystem/filesystem.warrant` (`VER37` §5–§6 / `VER39`).

## Two-sided verification

1. **Upward (Anti-Hyrum's Law against callers — `src/shatter.ts`):**
   - `runAgainstShatteringDoubles` replays consumer tests across 6 mandatory adversarial schedules and 64 seeded PRNG schedules, actively shattering every `UNSPECIFIED` dimension (`readDir` ordering, concurrent `linearizable` async settlement via `TurnLinearizer`, and witness formatting variants) and reporting deterministic `HyrumRelianceError` replay recipes.
   - `createShatterShim` wraps real implementations inside `*-composition` integration tests.
2. **Downward (Implementation Conformance, PBT, Fuzz & CWE Closure — `src/conformance.ts`):**
   - `runDownwardVerification` executes 24 deterministic unit/promise vectors, 200 stateful PBT equivalence trials, 256 hostile fuzz mutations, 5 CWE closure suites (`CWE-22`, `CWE-176`, `CWE-209`, `CWE-400`, `CWE-1321`), and exhaustive 128-valuation propositional guard exclusivity checking.
