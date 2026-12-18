# Changelog

All notable changes to this package will be documented in this file.

## Unreleased

### Added

- Add `try_parse_lattice`, which returns lexical and syntax errors (and the recursion-depth refusal) as `Err(String)` instead of panicking; `parse_lattice`/`create_lattice_parser` keep their documented panic on lexical errors. Found by the LP-4b hostile-input sweep (issue #21902): a stray byte such as `$` or NUL panicked inside `tokenize_lattice`.
- Add `tests/hostile_input.rs` (issue #21902, LP-4b of epic #21869): truncation at every prefix, delete/duplicate each token, unterminated delimiters, hostile bytes (NUL, `$`, quotes, emoji, ...) spliced at every char boundary, 1e5-deep nesting of each bracket kind, and 1e5-wide (plus 20k-wide) flat chains with a linear-scaling ratio check, built with the `hostile-input-mutations` dev-dependency. Pass = `Ok` or `Err`, never a panic, stack overflow or super-linear blow-up.

## [0.1.0] - 2026-03-23

### Added

- Initial implementation of the Lattice CSS superset parser
- `parse_lattice(source: &str) -> GrammarASTNode` — parse Lattice source to an AST (panics on syntax error)
- `create_lattice_parser(source: &str) -> GrammarParser` — create a reusable parser instance
- Re-export of `ASTNodeOrToken` for downstream crates
- Grammar-driven parsing via `lattice.grammar` grammar file read at runtime
- Full AST support for Lattice constructs: `variable_declaration`, `mixin_definition`, `include_directive`, `if_directive`, `for_directive`, `each_directive`, `function_definition`, `return_directive`, `use_directive`
- Full CSS support: `qualified_rule`, `at_rule`, `selector_list`, `complex_selector`, `compound_selector`, `class_selector`, `id_selector`, `pseudo_class`, `pseudo_element`, `attribute_selector`, `declaration`, `value_list`
- 20 unit tests with recursive `find_rule` helper to verify grammar rule presence in AST
