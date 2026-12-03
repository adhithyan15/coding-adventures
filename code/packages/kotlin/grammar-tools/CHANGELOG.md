# Changelog

## [Unreleased]

### Changed
- Migrated test suite from JUnit 5 / `kotlin.test` to zero-dependency `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `expect`) emitting TAP v14 output.
- Wired `kotlin/test-bootstrap` in `BUILD`, `BUILD_windows`, and `settings.gradle.kts`, and ignored `.kotlin/` in `.gitignore`.

## 0.1.0 — 2026-04-04

### Added
- Token grammar types, parser, and validator
- Parser grammar types, recursive descent parser, and validator
- Cross-validator for token/parser grammar consistency
- Full test suite
