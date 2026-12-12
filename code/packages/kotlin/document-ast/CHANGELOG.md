# Changelog

## 0.2.0 — 2026-12-01

### Changed
- Migrated test suite from JUnit 5 / `kotlin.test` to zero-dependency `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `expect`) emitting TAP v14 output.
- Wired `kotlin/test-bootstrap` in `BUILD`, `BUILD_windows`, `build.gradle.kts`, and `settings.gradle.kts`.

## 0.1.0 — 2026-04-04

### Added
- Sealed interface hierarchy: Node, BlockNode, InlineNode
- 13 block node types, 11 inline node types
- TableAlignment enum
- Full test suite with exhaustive when-expression tests
