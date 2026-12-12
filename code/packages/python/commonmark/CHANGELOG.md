# Changelog — coding-adventures-commonmark

## [Unreleased]

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_commonmark.py`).

## [0.1.0] — 2026-03-24

### Added

- Initial Python port of the TypeScript `@coding-adventures/commonmark` package.
- Thin pipeline re-export: `parse()` from `coding_adventures_commonmark_parser` and
  `to_html()` from `coding_adventures_document_ast_to_html`.
- `RenderOptions` re-export for sanitize option.
- 100% test coverage.
