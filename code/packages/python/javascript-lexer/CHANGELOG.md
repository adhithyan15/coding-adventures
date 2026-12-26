# Changelog

All notable changes to the JavaScript Lexer package will be documented in this file.

## [Unreleased]

### Fixed

- `` `${ `` followed by n `}` no longer lexes in O(n²) time in es2015–es2025
  (#21923). This lexer reads `code/grammars/ecmascript/es20xx.tokens` at run
  time, so the fix is the grammar's: `on RBRACE in template -> set-mode div`
  and `on RBRACE in template_div -> set-mode div` leave the template modes at a
  `}` that is neither TEMPLATE_MIDDLE nor TEMPLATE_TAIL. 10,000 braces took
  6.7 s before and 0.1 s after; 100,000 now take about 1 s. Valid templates lex
  exactly as before (29-input corpus, all 11 editions).

### Added

- `TestUnterminatedTemplate`: the mode after a bare RBRACE (`/x/` must lex as
  SLASH NAME SLASH, not REGEX) in all 11 editions, a valid-template positive
  control, and `` `${ `` + 100,000 braces in es2015 and es2025 after a
  10,000-brace probe (2 s and 30 s bounds).

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_javascript_lexer.py`).

## [0.2.0] - 2026-04-05

### Added
- `version` parameter added to `tokenize_javascript()` and `create_javascript_lexer()`.
  Pass any of the 14 valid ECMAScript version strings to load the corresponding
  versioned grammar file from `code/grammars/ecmascript/`. Omitting `version`
  (or passing `None` / `""`) loads the generic `javascript.tokens` — backward compatible.
- `_resolve_tokens_path(version)` private helper mapping version strings to paths.
- `_VALID_VERSIONS` frozenset covering `"es1"`, `"es3"`, `"es5"`, and
  `"es2015"` through `"es2025"`.
- Raises `ValueError` with a clear message for unknown version strings.
- 18 new version-specific tests (one per version + error + factory); 100% coverage.

## [0.1.0] - 2026-03-19

### Added
- Initial release of the JavaScript lexer package.
- `tokenize_javascript()` function that tokenizes JavaScript source code using the grammar-driven lexer.
- `create_javascript_lexer()` factory function for creating a `GrammarLexer` configured for JavaScript.
- JavaScript token grammar file (`javascript.tokens`) with support for:
  - JavaScript keywords: `let`, `const`, `var`, `function`, `if`, `else`, `while`, `for`, `return`, `class`, `true`, `false`, `null`, `undefined`, etc.
  - JavaScript-specific operators: `===`, `!==`, `=>`, `==`, `!=`, `<=`, `>=`
  - Delimiters: `()`, `{}`, `[]`, `;`, `,`, `:`, `.`
  - `$` in identifiers
- Comprehensive test suite with 80%+ coverage.
