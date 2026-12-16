# Changelog

## [Unreleased]

### Changed
- Migrated tests from kotlin.test/JUnit 5 to test-bootstrap (L0 runner, TAP output); wired BUILD, BUILD_windows and settings.gradle.kts.

## 0.1.0 — 2026-04-04

### Added
- Token data class with type, value, line, column, typeName, flags
- GrammarLexer — grammar-driven tokenizer using TokenGrammar
- Full test suite
