# Changelog

All notable changes to the `coding-adventures-css-lexer` crate will be documented in this file.

## Unreleased

### Added

- Add `tests/hostile_input.rs` (issue #21902, LP-4b of epic #21869): truncation at every prefix, delete/duplicate each token, unterminated delimiters, hostile bytes (NUL, `$`, quotes, emoji, ...) spliced at every char boundary, 1e5-deep nesting of each bracket kind, and 1e5-wide (plus 20k-wide) flat chains with a linear-scaling ratio check, built with the `hostile-input-mutations` dev-dependency. Pass = `Ok` or `Err`, never a panic, stack overflow or super-linear blow-up. Lexer-only: no depth-exceeded signal exists at this layer.

## [0.1.0] - 2026-03-21

### Added
- `create_css_lexer(source)` — factory function that loads `css.tokens` and returns a configured `GrammarLexer`.
- `tokenize_css(source)` — convenience function that tokenizes CSS source and returns `Vec<Token>`.
- Loads grammar from `css.tokens` using `env!("CARGO_MANIFEST_DIR")` for reliable path resolution.
- Test suite covering simple rules, dimensions, hash tokens, strings, at-keywords, whitespace/comment skipping, delimiters, multiple selectors, and the factory function.
