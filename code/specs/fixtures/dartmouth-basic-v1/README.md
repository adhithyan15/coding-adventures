# Dartmouth BASIC Conformance Corpus (`dartmouth-basic-v1`)

Language-neutral conformance corpus for 1964 Dartmouth BASIC lexers and
grammar-driven parsers.

## Pinned Grammar Provenance

- `code/grammars/dartmouth_basic/dartmouth_basic.tokens`:
  SHA-256 `a6a22f56ab55330cb39febf2559142a40e4e3bb0d697c67a2ab419c5bf633779`
- `code/grammars/dartmouth_basic/dartmouth_basic.grammar`:
  SHA-256 `3aad87ff0db83b348f0d5f85176ea2478aef06e81327d72d66ce44fc4303f1b4`

## Scope

Covers 36 literal vectors across:
- Empty programs, empty numbered lines, and multi-line programs
- `LINE_NUM` relabeling at start of line vs `NUMBER` in expressions/targets
- `REM` comment suppression preserving `REM` and terminating `NEWLINE`
- All 17 statement forms (`LET`, `PRINT`, `INPUT`, `IF`, `GOTO`, `GOSUB`,
  `RETURN`, `FOR`, `NEXT`, `END`, `STOP`, `REM`, `READ`, `DATA`, `RESTORE`,
  `DIM` 1D/2D, `DEF`)
- Expression precedence (`+`/`-` < `*`/`/` < right-associative `^` < unary `-`
  < `primary` including `BUILTIN_FN`, `USER_FN`, scalar/array `variable`, and
  parentheses)
- Error rejections (`syntaxError`, `lexicalError`, `nestingTooDeep`) including
  bare `NEWLINE`, unnumbered statements, missing trailing `NEWLINE` on `END`
  and `REM`, trailing garbage, unrecognized `@`, and deep `(` / `^` nesting
  (`> 128`).

## Files

- `schema.json` — JSON Schema for `cases.json`.
- `cases.json` — 36 literal conformance vectors.
- `CHANGELOG.d/` — Sharded CI-S20 changelog entries.
