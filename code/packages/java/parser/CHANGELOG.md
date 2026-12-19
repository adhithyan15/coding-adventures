# Changelog

## [Unreleased]

### Changed
- Migrated tests from JUnit 5 to test-bootstrap (L0 runner, TAP output); wired BUILD, BUILD_windows and settings.gradle.kts.

## 0.1.0 — 2026-04-04

### Added
- `ASTNode` — generic AST node with position tracking
- `GrammarParser` — recursive descent parser driven by ParserGrammar
- Packrat memoization for all (rule, position) pairs
- Support for all EBNF constructs
- Full test suite
