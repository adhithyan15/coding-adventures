### Added — opt-in Pomsky positive exact-count literal profile

- Add `parse_exact_literal`, `translate_exact_literal` and
  `compile_exact_literal` for one nonempty printable-ASCII quoted body with a
  canonical count from 1 through 256. Earlier profiles and defaults are
  unchanged.
- Recognize through checked-in projections of the canonical grammar pair and
  the shared lexer/parser; bound each admission stage; keep Literal-plus-Repeat
  IR and mandatory whole-candidate checked construction.
- Report `{0}` as unsupported, and leading zeroes and unterminated quotes as
  syntax errors, rather than exhausted budgets or unimplemented syntax.
  Unbalanced or nested braces are syntax errors only within the five-token
  ceiling and when no second count is met first; otherwise they are
  unimplemented syntax. A count is classified as unsupported or over limit only
  inside a well-formed source.
- Lex in linear time: an `UNTERMINATED` token stops repeated unclosed quotes
  from restarting a scan to the end of the source.
- Run all 846 retained official scope cells through the frontend, with
  stage-boundary, storage-refusal and owned-fault negative controls. See
  `EXACT-COUNT-QUALIFICATION.md`. No performance claim is made.
