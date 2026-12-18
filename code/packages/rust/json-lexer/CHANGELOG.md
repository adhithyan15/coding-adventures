# Changelog

All notable changes to this project will be documented in this file.

## Unreleased

### Added

- Add `tests/hostile_input.rs` (issue #21902, LP-4b of epic #21869): truncation at every prefix, delete/duplicate each token, unterminated delimiters, hostile bytes (NUL, `$`, quotes, emoji, ...) spliced at every char boundary, 1e5-deep nesting of each bracket kind, and 1e5-wide (plus 20k-wide) flat chains with a linear-scaling ratio check, built with the `hostile-input-mutations` dev-dependency. Pass = `Ok` or `Err`, never a panic, stack overflow or super-linear blow-up. Lexer-only: no depth-exceeded signal exists at this layer.

## [0.2.0] - 2026-07-06

### Added

- `try_tokenize_json()` — like `tokenize_json()` but returns `Result<Vec<Token>, String>`
  instead of panicking on a malformed input. Use it on **untrusted** bytes (a
  file, a network payload) where malformed JSON is an ordinary error to handle,
  not a reason to abort the process. The panicking `tokenize_json()` remains for
  pre-validated input.
- 2 tests: valid input returns `Ok`; a character the grammar cannot lex returns
  `Err` (never panics).

## [0.1.0] - 2026-03-20

### Added

- Initial release of the JSON lexer crate.
- `create_json_lexer()` factory function returning a `GrammarLexer` configured for JSON.
- `tokenize_json()` convenience function returning `Vec<Token>` directly.
- Loads the `json.tokens` grammar file at runtime from the shared `grammars/` directory.
- Supports all JSON token types: STRING, NUMBER, TRUE, FALSE, NULL, LBRACE, RBRACE, LBRACKET, RBRACKET, COLON, COMMA.
- Whitespace (spaces, tabs, newlines, carriage returns) is silently skipped.
- 17 unit tests covering numbers (integer, negative, decimal, exponent), strings (basic, escapes, empty), literals (true/false/null), structural tokens, objects, arrays, nested structures, empty containers, and the factory function.
