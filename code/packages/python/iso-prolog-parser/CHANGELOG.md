# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_iso_prolog_parser.py`).

## [0.1.1] - 2026-08-17

### Fixed

- Eliminated runtime grammar loading: `create_iso_prolog_parser` now
  imports a pre-compiled `_grammar` module instead of reading and parsing
  the `.grammar` file from `code/grammars/` on every call. The old code
  walked out of the installed package's own directory to a
  monorepo-relative path that a published PyPI package does not ship, so
  `pip install` + first use would raise `FileNotFoundError`.

## [0.1.0] - 2026-04-23

### Added

- ISO/Core Prolog parser package
- `code/grammars/prolog/iso.grammar`
- `create_iso_prolog_parser`, `parse_iso_ast`, `parse_iso_source`,
  `parse_iso_program`, and `parse_iso_query`
- grammar and executable-source support for DCG rules (`-->`)
