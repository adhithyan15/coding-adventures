# Changelog

## [Unreleased]

### Fixed

- `` `${ `` followed by n `}` no longer lexes in O(n²) time in es2025 (#21923).
  The embedded es2025 transitions table now carries `on RBRACE in template ->
  set-mode div` and `on RBRACE in template_div -> set-mode div`, so a `}` that
  is neither TEMPLATE_MIDDLE nor TEMPLATE_TAIL (an unterminated template) leaves
  the template modes instead of retrying both forward scans at every later
  `}`. 8,000 braces took 1.25 s before and 3 ms after; 100,000 take about
  45 ms. Valid templates lex as before.
- Only the `Transitions` field of `tokenGrammarES2025` is regenerated, by
  splicing in that field from `grammar-tools compile-tokens --force` output.
  A full regeneration is not possible yet: today's es2015–es2025 `.tokens`
  use `\u2028`/`\u2029` escapes, which Go's `regexp` rejects (the generator
  refuses them without `--force`). The regenerated table also adds `BIGINT`
  to the value-producing rule and refreshes line numbers, as the source has
  them. es2015–es2024 embed no lexer modes, so they never reach the template
  modes and are unaffected.

### Added

- Regression tests: the mode after a bare RBRACE (a `/x/` after it must lex as
  SLASH NAME SLASH, not REGEX), a valid-template positive control, and
  `` `${ `` + 100,000 `}` in every edition with a 20,000-brace probe (2 s
  bound) and a 10 s bound.

## [0.3.0] - 2026-07-13

### Changed

- The token grammar is now embedded at compile time as native Go data in
  `grammar_data.go` and consumed directly by the loader; the package no longer
  reads `code/grammars/**` at run time via `runtime.Caller`. This drops the
  filesystem capability (empty `required_capabilities.json`, `gen_capabilities.go`
  removed), lets the package build and run standalone, and fixes the previously
  dead embedded grammar (the old `_grammar.go` name is ignored by the Go
  toolchain because of its leading underscore).

## [0.2.0] - 2026-04-05

### Added
- `version string` parameter added to `TokenizeJavascript`, `CreateJavascriptLexer`,
  and the internal `getGrammarPath` helper.
- Valid versions: `"es1"`, `"es3"`, `"es5"`, `"es2015"`, `"es2016"`, `"es2017"`,
  `"es2018"`, `"es2019"`, `"es2020"`, `"es2021"`, `"es2022"`, `"es2023"`,
  `"es2024"`, `"es2025"`.
- Empty string `""` preserves the pre-0.2.0 behaviour (uses the generic
  `javascript.tokens` grammar), keeping existing callers backward-compatible.
- Unknown version strings return a descriptive error rather than silently
  falling back to the generic grammar.
- `required_capabilities.json` updated to declare all 15 allowed grammar file
  paths (1 generic + 14 versioned).
- `gen_capabilities.go` updated with 15 `_allowedPath_N` vars and updated
  `ReadFile` capability guard to match any of the 15 allowed paths.
- 15 new tests covering each versioned grammar and the error path for unknown
  versions.

## [0.1.0] - 2026-03-19

### Added
- Initial release of the Go JavaScript lexer package.
- `TokenizeJavascript()` function that tokenizes JavaScript source code using the grammar-driven lexer.
- `CreateJavascriptLexer()` factory function.
- Loads `javascript.tokens` from `code/grammars/`.
