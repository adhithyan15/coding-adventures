# Changelog

All notable changes to `coding_adventures_excel_parser` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed
- `maxNestingDepth` is temporarily 20, down from Excel's own 64 (#22210).
  - The shared grammar parser now refuses any parse that would need more
    than its fixed frame budget. The budget keeps four times headroom below
    the smallest stack overflow measured on the Dart VM.
  - A delimiter level costs 58 frame units for plain parentheses, 74 for
    nested `IF(`, and 94 for the worst shape found (one operator per
    precedence level in front of each nested call).
  - On the old engine, 64 levels had only about 2 to 2.7 times headroom for
    ordinary nesting and 1.6 times for that worst shape. The worst shape
    parses at 20 levels and is refused by the parser at 21.
  - The engine-slimming follow-up to #22210 is expected to restore 64.
- The grammar parser now runs with `maxRuleDepth` (new constant, the
  parser's ceiling of 1,024) unless the caller's options choose a
  `maxDepth`. The parser's default of 256 rules would stop the worst shape
  at 19 levels. Trace settings in the caller's options are kept.
- A `GrammarDepthExceededError` from the grammar parser is now reported as
  `ExcelParseException.nestingTooDeep()`, not as a syntax error. Callers
  never see the parser's own depth error.
- Tests: the at-ceiling and one-over cases cover the worst shape. A new test
  pins that the parser itself refuses it one level over the ceiling. The
  mixed-delimiter case is derived from `maxNestingDepth`.

## [0.1.0] - 2026-11-21

### Added
- Grammar-driven parser for Excel formulas using the pre-compiled `excel.grammar`.
- Produces `ASTNode` parse trees rooted at `formula`.
- `normalizeExcelReferenceTokens` whole-row/whole-column range reclassification matching the TypeScript lane.
- Pre-parse delimiter nesting depth defense (`maxNestingDepth = 64`) and token count ceiling (`maxTokenCount = 65536`).
- Centralized error catalog, sealed exceptions, and payload-blind diagnostics per Standing Rule #20.
