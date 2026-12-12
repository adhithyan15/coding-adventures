# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Migrated test runner from `pytest` / `pytest-cov` to `coding_adventures_test_bootstrap` TAP v14 runner.

## [0.1.1] - 2026-08-17

### Fixed

- Eliminated runtime grammar loading: `create_prolog_parser` now imports a
  pre-compiled `_grammar` module instead of reading and parsing the
  `.grammar` file from `code/grammars/` on every call. The old code walked
  out of the installed package's own directory to a monorepo-relative
  path that a published PyPI package does not ship, so `pip install` +
  first use would raise `FileNotFoundError`.

## [0.1.0] - 2026-04-23

### Added

- first executable Prolog parser package
- `code/grammars/prolog.grammar` as the parser syntax source of truth
- `create_prolog_parser`, `parse_ast`, `parse_source`, `parse_program`, and
  `parse_query`
- `lower_ast` so dialect-specific parser packages can reuse executable lowering
- lowering for facts, rules, queries, terms, lists, conjunction, disjunction,
  cut, unification, and disequality
- end-to-end tests proving parsed source executes through `logic-engine`
