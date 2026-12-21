# Changelog

All notable changes to `coding_adventures_vhdl_parser` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed
- `maxNestingDepth` is temporarily 17, down from 64 (#22210).
  - The shared grammar parser now refuses any parse that would need more
    than its fixed frame budget. The budget keeps four times headroom below
    the smallest stack overflow measured on the Dart VM.
  - A counted level costs 54 frame units for a plain parenthesis, 83 for a
    nested aggregate, and 108 for the worst shape found (one operator per
    precedence level before each nested aggregate).
  - On the old engine, 64 levels had only about 2.7 times headroom for
    plain parentheses and 1.35 times for that worst shape. The worst shape
    parses at 17 levels in every edition, and the parser refuses it at 18.
  - The engine-slimming follow-up to #22210 is expected to restore 64.
- The grammar parser now runs with `maxRuleDepth` (new constant, the
  parser's ceiling of 1,024) unless the caller's options choose a
  `maxDepth`. The parser's default of 256 rules would stop the worst shape
  at 16 levels. Trace settings in the caller's options are kept.
- A `GrammarDepthExceededError` from the grammar parser is now reported as
  `VhdlParseException.nestingTooDeep()`, not as a syntax error. Callers
  never see the parser's own depth error. The `StackOverflowError`
  backstop is kept.
- Tests:
  - the worst shape parses at the ceiling in every edition;
  - one level more is refused cleanly by the pre-check;
  - the parser itself refuses one level more (pins the measurement);
  - trace-only options still get `maxRuleDepth`;
  - a low caller `maxDepth` maps to `nestingTooDeep`;
  - the mixed if/paren case is derived from the ceiling.

## [0.1.0] - 2026-11-21

### Added
- Grammar-driven parser for VHDL with embedded 1987, 1993, 2002, 2008 and 2019 parser grammars.
- Produces `ASTNode` parse trees rooted at `design_file`.
- Combined nesting depth defense (`maxNestingDepth = 64`) over parentheses, block-opening keywords and prefix-operator chains, plus a token ceiling (`maxTokenCount = 65536`) and a typed stack-overflow backstop.
- Centralized error catalog, sealed exceptions, and payload-blind diagnostics per Standing Rule #20.
