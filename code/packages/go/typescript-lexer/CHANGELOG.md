# Changelog

## [Unreleased]

### Changed

- The shared `ts5.8.tokens` now declares F10 lexer modes copied from ES2025
  (F12 T3a, #21879): a `/` after a value is division
  (`SLASH`/`SLASH_EQUALS` in the `div` mode), and template literals with
  substitutions lex as `TEMPLATE_HEAD`/`TEMPLATE_MIDDLE`/`TEMPLATE_TAIL`
  instead of failing. Substitutions containing operators or braces still
  need F10 regions (#21917), which replace the `template_div` mode in a
  later change. A bare `}` in the template modes (an unterminated
  template) switches to `div`, so `` `${ `` followed by n braces lexes in
  linear time instead of O(n²) (regression test included where the package
  has one). The ts5.8 block of `grammar_data.go` is regenerated.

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
- `version string` parameter added to `TokenizeTypescript`, `CreateTypescriptLexer`,
  and the internal `getGrammarPath` helper.
- Valid versions: `"ts1.0"`, `"ts2.0"`, `"ts3.0"`, `"ts4.0"`, `"ts5.0"`, `"ts5.8"`.
- Empty string `""` preserves the pre-0.2.0 behaviour (uses the generic
  `typescript.tokens` grammar), keeping existing callers backward-compatible.
- Unknown version strings return a descriptive error rather than silently
  falling back to the generic grammar.
- `required_capabilities.json` updated to declare all 7 allowed grammar file
  paths (1 generic + 6 versioned).
- `gen_capabilities.go` updated with 7 `_allowedPath_N` vars and updated
  `ReadFile` capability guard to match any of the 7 allowed paths.
- 7 new tests covering each versioned grammar and the error path for unknown
  versions.

## [0.1.0] - 2026-03-19

### Added
- Initial release of the Go TypeScript lexer package.
- `TokenizeTypescript()` function that tokenizes TypeScript source code using the grammar-driven lexer.
- `CreateTypescriptLexer()` factory function.
- Loads `typescript.tokens` from `code/grammars/`.
- Supports TypeScript-specific keywords: `interface`, `type`, `number`, `string`, `boolean`, etc.
