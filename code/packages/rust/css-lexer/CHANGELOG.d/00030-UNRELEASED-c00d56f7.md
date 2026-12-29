## Unreleased

### Fixed
- A number's exponent stays with the number: `1e308` is one NUMBER, `1e3%` one
  PERCENTAGE, `1e3px` one DIMENSION (#23336). Before, each split after the
  `e`.

### Security
- `try_tokenize_css` refuses more than 2 MiB (`MAX_CSS_SOURCE_BYTES`) or
  262144 tokens (`MAX_CSS_TOKENS`) with a `LexerError`; nothing is truncated
  (CWE-400).

### Added
- Token-boundary properties, large-input fuzzing and a Warrant file,
  `code/specs/css-lexer.warrant`.

- `CssLexerOptions` and `try_tokenize_css_with_options`: the size limits are
  configurable defaults.
