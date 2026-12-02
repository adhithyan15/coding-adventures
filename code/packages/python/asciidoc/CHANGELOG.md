# Changelog

## Unreleased

- Migrated test suite off `pytest` / `pytest-cov` onto zero-dependency `coding_adventures_test_bootstrap` (`Suite` + TAP v14 `run_main`).

## 0.1.0 — 2026-04-04

Initial release.

- `to_html(text)` — single-call AsciiDoc → HTML conversion.
- Depends on `coding-adventures-asciidoc-parser` and
  `coding-adventures-document-ast-to-html`.
