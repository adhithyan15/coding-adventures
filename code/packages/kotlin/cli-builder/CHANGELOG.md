# Changelog

## 0.2.0 - 2026-12-01

- Migrate test suite from JUnit 5 / `kotlin.test` to zero-dependency `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `expect`) emitting TAP v14 output.
- Wire `kotlin/test-bootstrap` in `BUILD`, `BUILD_windows`, `build.gradle.kts`, and `settings.gradle.kts`.

## 0.1.0

- Add initial Kotlin implementation of `cli-builder`
- Implement spec validation, help generation, and argv parsing
- Cover count flags, enum `default_when_present`, variadic arguments, and builtins
