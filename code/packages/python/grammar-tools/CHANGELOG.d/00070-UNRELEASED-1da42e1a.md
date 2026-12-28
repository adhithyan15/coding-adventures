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

