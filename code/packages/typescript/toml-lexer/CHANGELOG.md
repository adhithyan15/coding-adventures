# Changelog

All notable changes to the TOML Lexer package will be documented in this file.

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).

### Security
- Make the multiline-basic-string grammar branches disjoint so unterminated
  newline-heavy input is rejected in linear time instead of triggering
  catastrophic regular-expression backtracking.
- Reject lone carriage returns in every string form, preserve one or two
  delimiter-adjacent quotes in multiline strings, and expose the generic
  lexer's optional token-emission bound.
- Enforce TOML's leading-zero and underscore rules for numeric literals and
  reject forbidden raw comment controls instead of silently skipping them.

## [0.1.1] - 2026-08-17

### Fixed
- Eliminated runtime grammar loading: `tokenizeToml` now imports a pre-compiled `_grammar.ts` instead of `readFileSync`-ing `toml.tokens` from `code/grammars/` on every call. The old code walked out of the installed package's own directory to a monorepo-relative path that a published npm package does not ship, so `npm install` + first use would throw `ENOENT`. (`toml-parser` was already correctly wired to a compiled grammar and needed no change.)

## [0.1.0] - 2026-03-21

### Added

- Initial release of the TOML lexer.
- `tokenizeTOML()` function that tokenizes TOML text using the grammar-driven lexer engine.
- Loads `toml.tokens` grammar file defining all TOML v1.0.0 token types.
- Four string types: basic, literal, multi-line basic, multi-line literal.
- Date/time literals: offset datetime, local datetime, local date, local time.
- Multiple integer formats: decimal, hexadecimal (0x), octal (0o), binary (0b).
- Float formats: decimal, scientific notation, special values (inf, nan).
- Bare key recognition for unquoted TOML key names.
- Newline-sensitive tokenization (NEWLINE tokens emitted between lines).
- Comment skipping (# to end of line).
- `escapes: none` support for deferring escape processing to the semantic layer.
- Comprehensive test suite covering all TOML token types, ordering, newlines, comments, and position tracking.
