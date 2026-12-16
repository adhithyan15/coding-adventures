# Changelog

## [Unreleased]

### Changed

- Replace the Jackson fixture decoder with a test-private `Node.kt` over the in-repo `java/json-value` package and a test-private `JsonText.kt` that renders the serialized projection; every case and assertion is preserved. `jackson-databind` is no longer a test dependency; Maven Central is still needed for the Kotlin plugin/stdlib and JaCoCo. Keeps the 95% JaCoCo line coverage gate on `runTests`. `BUILD` and `BUILD_windows` now declare the `java/json-value` chain in `# build-tool: deps=`.

## 0.2.0 - 2026-12-01

- Migrate test suite from JUnit 5 / `kotlin.test` to zero-dependency `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `expect`) emitting TAP v14 output while keeping JaCoCo attached to `runTests`.
- Wire `kotlin/test-bootstrap` in `BUILD`, `BUILD_windows`, `build.gradle.kts`, and `settings.gradle.kts`.

## 0.1.0 - 2026-09-20

- Add the portable, bounded DER TLV decoder and cursor.
- Consume all 54 language-neutral conformance cases.
- Enforce warnings-as-errors and 95% JaCoCo line coverage.
