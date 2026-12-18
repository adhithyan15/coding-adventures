# Changelog

All notable changes to the `coding-adventures-css-parser` crate will be documented in this file.

## Unreleased

### Added

- Add `try_parse_css`, which returns lexical and syntax errors (and the recursion-depth refusal) as `Err(String)` instead of panicking; `parse_css`/`create_css_parser` keep their documented panic on lexical errors. Found by the LP-4b hostile-input sweep (issue #21902): `parse_css("$")` panicked inside `tokenize_css`.
- Add `tests/hostile_input.rs` (issue #21902, LP-4b of epic #21869): truncation at every prefix, delete/duplicate each token, unterminated delimiters, hostile bytes (NUL, `$`, quotes, emoji, ...) spliced at every char boundary, 1e5-deep nesting of each bracket kind, and 1e5-wide (plus 20k-wide) flat chains with a linear-scaling ratio check, built with the `hostile-input-mutations` dev-dependency. Pass = `Ok` or `Err`, never a panic, stack overflow or super-linear blow-up.

## [0.1.1] - 2026-07-18

### Fixed
- **Security hardening**: `create_css_parser` never called `GrammarParser::with_max_depth`, leaving every caller (including this crate's own `parse_css`) exposed to a native-stack-overflow DoS from adversarial deeply-nested input. Added a `MAX_RULE_DEPTH = 170` cap, derived from independently measuring `css.grammar`'s five distinct self-referential recursion shapes (nested qualified-rule blocks, nested `@media` at-rules, nested `@supports`/paren conditions, nested `calc()` calls, nested `:not()` pseudo-class args) — binary search over candidate `with_max_depth` values against a 5000-deep adversarial input per shape. Binding floor: nested `@media` at 247/248 (safe/crash). Cap sits ~31% below that. 3 new depth-guard regression tests.

## [0.1.0] - 2026-03-21

### Added
- `create_css_parser(source)` — factory function that loads `css.grammar` and returns a configured `GrammarParser`.
- `parse_css(source)` — convenience function that parses CSS source and returns a `GrammarASTNode`.
- Loads grammar from `css.grammar` using `env!("CARGO_MANIFEST_DIR")` for reliable path resolution.
- Test suite covering simple rules, multiple declarations, multiple rules, class/ID selectors, at-rules, empty stylesheets, descendant selectors, whitespace handling, and the factory function.
