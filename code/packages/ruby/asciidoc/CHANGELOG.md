# Changelog

## [Unreleased]

### Changed

- Port test suite from `minitest` / `simplecov` / `rake` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`test/test_asciidoc.rb`) and add `BUILD_windows`.

## 0.1.0 — 2026-04-04

Initial release.

- `CodingAdventures::Asciidoc.to_html(text)` — single-call AsciiDoc → HTML.
- Depends on `coding_adventures_asciidoc_parser` and
  `coding_adventures_document_ast_to_html`.
