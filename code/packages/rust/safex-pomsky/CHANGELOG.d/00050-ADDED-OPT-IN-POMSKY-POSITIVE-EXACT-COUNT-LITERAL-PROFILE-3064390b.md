### Added — opt-in Pomsky positive exact-count literal profile

- Add `parse_exact_literal`, `translate_exact_literal` and
  `compile_exact_literal` for one nonempty printable-ASCII quoted body with a
  canonical count from 1 through 256. Earlier profiles and defaults are
  unchanged.
- Recognize through checked-in projections of the canonical grammar pair and
  the shared lexer/parser; bound each admission stage; keep Literal-plus-Repeat
  IR and mandatory whole-candidate checked construction.
- Report `{0}` as unsupported and leading zeroes as syntax errors rather than
  exhausted budgets.
- Run all 846 retained official scope cells through the frontend, with
  stage-boundary, storage-refusal and owned-fault negative controls. See
  `EXACT-COUNT-QUALIFICATION.md`. No performance claim is made.
