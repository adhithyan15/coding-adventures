# Changelog

All notable changes to the parser package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased] — F12 phase 1: never consume a LEX_ERROR token (#21952)

### Added
- `GrammarParser` refuses an F12 `LEX_ERROR` token (type name
  `"LEX_ERROR"`, `LEX_ERROR_TYPE_NAME`) in literal matches and token
  references, including a reference spelled `LEX_ERROR`. Each refusal still
  records its expected-token failure, so the error message names what was
  expected at the bad text. The grammar lexer's new `next_token()` returns
  such a token for text it cannot lex; without this guard a literal, which
  matches by text alone, would take a reserved word's `LEX_ERROR` (`x.enum`
  with `enum` reserved) as the keyword. Since nothing can step over a
  `LEX_ERROR`, the EOF after it never ends a parse successfully. Mirrors the
  Go (#22166) and Rust parser guards.
- `tests/test_lex_error.py`: literal and reference refusals, nullable start
  rules, an explicit EOF reference, a negative lookahead, an optional and a
  repetition before the error, and a hand-built `LEX_ERROR`, each with a
  positive control.

### Changed
- Formatting only: the one over-long line in `grammar_parser.py` is wrapped,
  so the file passes `ruff check`.

## [Unreleased]

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [0.1.0] - Unreleased

### Added
- Initial package scaffolding with pyproject.toml, src layout, and test structure
