## Unreleased — a `[` that starts a line starts a statement (#18778)

### Changed (re-review of #18778)

- The `LINE_START_LBRACKET` doc comment no longer claims a `String` token
  can never match the tag: only the Rust grammar parser skips `String`
  tokens for literals.  The other languages' parsers do not, so there
  `puts "[ line start"` does not parse, like `puts "<"` (#18798).

### Changed (review of #18778)

- The tag is now `[ line start` (the public constant `LINE_START_LBRACKET`),
  not `lbracket_line_start`.  A grammar literal matches a token's value
  whatever its type, and the first tag was an identifier, so the grammar's
  lookahead refused `puts lbracket_line_start`.  No name, keyword, number or
  operator can contain a space.

### Added

- **`tag_line_start_brackets`.**  A newline after a complete expression
  ends a Ruby statement, so a line that starts with `[` starts a new one:
  `x = 5` ⏎ `[1].each …` is two statements.  The legacy grammar ignores
  newlines and read `5[1].each …` (the C backend failed with `undefined
  method []`; `puts` ⏎ `[7].each …` printed the wrong thing everywhere).  A
  `[` with a `Newline` token between it and an expression-ending token is
  re-tagged `[ line start` (type still `LBracket`); the grammar's
  `index_suffix` and paren-less-call argument refuse that value.  All eras.
  Tests `bracket_starting_a_line_after_an_expression_is_retagged` and
  `bracket_that_continues_an_expression_is_left_alone`.
- `ends_expression`, the expression-ending test, now shared by the
  modifier-keyword pass and the new pass (no behaviour change for
  modifiers).

