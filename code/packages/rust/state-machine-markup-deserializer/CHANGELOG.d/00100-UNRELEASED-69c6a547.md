## [Unreleased]

### Added

- Lexer definitions may use `switch_to_if_appropriate_end_tag(yes, no)` (two
  non-empty state arguments).
- Extended serializer/deserializer round-trip tests to reconstruct executable
  DFA, NFA, and PDA machines from parsed `StateMachineDefinition` values.
- Added phase 1 transducer validation for `$any`, `$end`, transition actions,
  and `consume = false` EOF transitions.
- Added lexer-profile TOML lowering for `profile = "lexer/v1"` root fields,
  `[[tokens]]`, `[[inputs]]`, `[[registers]]`, `[[guards]]`, `[[fixtures]]`,
  inline matcher tables, and multiline string arrays.
- Added lexer-profile validation for duplicate token/register/input/guard
  identifiers, matcher references, done-state rules, and portable action/token
  references.
- Recognized the temporary-buffer conditional state-switch action in
  lexer-profile validation.
- Recognized the conditional appropriate-end-tag parse-error action in
  lexer-profile validation.

