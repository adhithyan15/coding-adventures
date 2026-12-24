# Changelog

All notable changes to the grammar-tools package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- F12 phase 2 (issue #21952, the Python row of the ports track): the
  `relex:` section of `.grammar` files (`grammar_tools.relex`), mirroring the
  Go port (#22263), itself a port of the TypeScript and Rust ones.
  - `RelexRule(target, sources, mode, line_number)` and
    `ParserGrammar.relex`: `None` without a section, so grammars without one
    parse, compare and compile exactly as before; an empty section gives an
    empty list. (The reference ports call `sources` `from`, a Python
    keyword.)
  - `extract_relex_section(source)` cuts the section out and blanks its
    lines, so every rule keeps its line number; `parse_parser_grammar` runs
    it first and reports its refusals as `ParserGrammarError`.
  - Refusals, with the reference ports' messages word for word: malformed
    lines (no `from`, no `in mode MODE`, bad terminal or mode names, missing
    or trailing `|`, a source listed twice), a target among its own
    sources, `EOF` or `LEX_ERROR` in a rule, a second section, a
    `(target, source)` pair declared twice. The caps are 4096 rules, 64
    sources per rule and 4096 characters per line (checked before the line
    is split; the line is split by hand, never by a backtracking regex).
  - `validate_parser_grammar` reports relex terminals missing from the token
    names (the synthetic tokens are not exempt); `cross_validate` reports
    relex terminals the `.tokens` file does not define and modes that are
    neither `default` nor one of its groups.
  - `compile_parser_grammar` emits `relex=[RelexRule(...)]` (and its import)
    only when the grammar has the section, so the compiled output of every
    other grammar is byte-identical. Names that are not plain `str` are
    refused rather than `repr`-ed into the generated file.
  - New tests: `tests/test_relex.py` (the Go suite case by case) and
    `tests/test_round_trip_repo.py`, which round-trips every `.grammar` and
    `.tokens` file in the repository through the compiler and covers the
    extended EBNF forms and transition-rule refusals. Package coverage
    88% -> 97%.

### Security (review of the T2 branch)
- `MAX_RELEX_PAIRS = 4096` (exported): a `relex:` section may declare at
  most 4096 distinct (target, from) pairs in all, refused with
  `Line N: Too many relex (target, from) pairs (max 4096)` on the line
  that would pass it. The rule cap and the per-rule source cap multiply to
  262,144 pairs, and the parser keeps a table entry per pair; a section of
  4096 one-source rules still fits. The reference ports have no such cap
  yet, so this message is Python's alone for now.
- `compile_parser_grammar` now checks a relex rule's `target` and `mode`
  are exactly `str`, and its `line_number` exactly `int` (not `bool`, not a
  subclass), before rendering them. A hand-built `RelexRule` holding a
  subclass that overrides `__repr__` could otherwise write code into the
  generated module; only the `sources` were checked before.

### Known gap (not changed here)
- `compile_token_grammar` does not emit `context_keywords` or
  `soft_keywords` (17 and 2 repository grammars use them); the new
  round-trip test documents it and checks every other field.

### Changed
- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).
- `parser_grammar.py` is ruff-clean (three formatting-only fixes).

## [0.4.2] - 2026-10-24

### Changed
- LANG84 E1/E8 syntax is refused with a clear "not implemented" error instead
  of being misread: a definition guard after an alias
  (`X = /x/ -> Y @line_start` used to become the alias `Y @line_start`) and an
  `if` condition list in a transition head (`on X if space_before -> pop` used
  to become the token name `X if space_before`). A bare `@line_start` suffix
  and `-> refuse` were already rejected. These features are implemented by the
  Rust grammar-tools only.
- Security review follow-up: an alias that contains `@` (a guard written
  without a space, `->Y@line_start`) is refused too, and `if` is found as a
  whitespace-delimited word, so a tab before it (`on X\tif …`) and a bare
  trailing `on X if -> …` are refused instead of read as a token name.

## [0.4.1] - 2026-08-17

### Fixed
- `compile_token_grammar` joined `groups` dict entries with `",\n".join(...)`
  even though `_compile_pattern_group` already self-terminates each entry
  with its own trailing `,` — producing a doubled comma (`,,`) and a
  `SyntaxError` in the generated Python file for any grammar with 2 or more
  pattern groups. Only ever exercised in tests with a single group, so this
  slipped through until `xml-lexer`'s migration hit it (`xml.tokens` has 5
  groups: `tag`, `comment`, `cdata`, `pi`, `pi_body`). Fixed the join, added
  a regression test with 2 groups asserting no doubled comma and a valid
  round-trip.
- Corrected `pyproject.toml`'s `version` field, which had drifted to
  `0.1.0` while this CHANGELOG had already reached `0.3.0` (and had an
  unreleased F10 feature on top, folded into this release as `0.4.0`
  below).

## [0.4.0] - F10 declarative lexer mode transitions

### Added
- `ModeTransition` and `TransitionAction` dataclasses, plus `start_mode` and
  `transitions` fields on `TokenGrammar`, porting the F10 declarative
  lexer-mode transition table (`F10-declarative-lexer-modes.md`) from the Rust
  reference. A `.tokens` grammar can declare context-sensitive lexing
  (regex-vs-division, template substitutions) as data rather than a callback.
- `.tokens` parsing: a `start_mode:` directive and a `transitions:` section
  (`on TOKENS [in MODE] -> ACTION, ...`; actions `set-mode`/`push`/`pop`/
  `enable-skip`/`disable-skip`; `KEYWORD="value"` guard). Validation rejects
  undefined target/guard modes and caps rule count (`MAX_TRANSITIONS`).
- `compile_token_grammar` emits the two new fields (the dataclass reprs are
  valid constructor source); the generated import line carries the new types.

### Notes
- Backward compatible: a grammar with no `transitions:`/`start_mode:` parses to
  empty defaults. Interpreting the table in the Python `lexer` package is a
  follow-up (mirrors the Rust grammar-tools → lexer split).

## [0.3.0] - 2026-03-26

### Added
- **Grammar compiler** (`compile_token_grammar`, `compile_parser_grammar`) in `grammar_tools.compiler`
  - Converts a parsed `TokenGrammar` or `ParserGrammar` into Python source code
  - Generated code embeds all grammar data as native Python data structures (no runtime I/O)
  - Round-trip fidelity: compiling then loading recreates an equivalent grammar object
  - Header comment in each generated file explains origin and how to regenerate
  - 33 new tests covering all grammar element types, edge cases, and round-trips

## [0.2.0] - 2026-03-20

### Added
- **CLI validation tool** (`python -m grammar_tools validate <tokens> <grammar>`)
  - Catches typos in token/rule references, duplicate names, invalid regex
  - `validate-tokens` and `validate-grammar` for individual file validation
  - Warnings (unused tokens) don't fail; errors (undefined refs) do
  - 22 tests covering all commands and edge cases
- **Configurable escape processing** via `escapes:` directive in `.tokens` files
  - `escapes: none` disables string escape processing (CSS uses hex escapes)
  - Backward-compatible: files without `escapes:` use default behavior
- **Error token support** via `errors:` section in `.tokens` files
  - Error patterns are tried as fallback when no normal token matches
  - Tokens have `is_error` semantic (e.g., BAD_STRING, BAD_URL for CSS)
  - Backward-compatible: files without `errors:` behave as before

## [0.1.0] - 2026-03-20

### Added
- Initial package scaffolding with pyproject.toml, src layout, and test structure
- `.tokens` file format parser and validator (`token_grammar.py`)
- `.grammar` file format parser and validator (`parser_grammar.py`)
- Cross-validator for checking `.tokens` and `.grammar` files together
- Comprehensive test suite with >80% coverage
