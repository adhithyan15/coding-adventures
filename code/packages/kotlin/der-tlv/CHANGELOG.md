# Changelog

## 0.2.0 - 2026-12-01

- Migrate test suite from JUnit 5 / `kotlin.test` to zero-dependency `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `expect`) emitting TAP v14 output while keeping JaCoCo attached to `runTests`.
- Wire `kotlin/test-bootstrap` in `BUILD`, `BUILD_windows`, `build.gradle.kts`, and `settings.gradle.kts`.

## 0.1.0 - 2026-09-20

- Add the portable, bounded DER TLV decoder and cursor.
- Consume all 54 language-neutral conformance cases.
- Enforce warnings-as-errors and 95% JaCoCo line coverage.
