# Changelog

## [Unreleased]

### Changed

- Migrate the test suite off JUnit 5 / `kotlin.test` and Jackson onto `kotlin/test-bootstrap` (`Suite`, `L0Runner`, TAP v14) with a small test-private `Check.kt` (assert* helpers on `expect`) and a test-private `Node.kt` that decodes the shared JSON fixtures with the in-repo `java/json-value` package; every case and assertion is preserved (the test-bootstrap TAP plan has at least as many cases as the JUnit/Jackson run had). `jackson-databind`, JUnit 5 and `kotlin.test` are no longer test dependencies; Maven Central is still needed for the Kotlin plugin/stdlib and JaCoCo. Keeps the 95% JaCoCo line coverage gate, now attached to the `runTests` JavaExec task. `BUILD` and `BUILD_windows` declare `# build-tool: deps=` for `kotlin/test-bootstrap` and the `java/json-value` chain, and `BUILD` takes the shared `jvm-test-bootstrap` lock.

## 0.1.0 — 2026-10-08

- Add immutable G2D01 transforms, composition, point/vector application, inverse, and factories.
- Consume every checked affine case from the language-neutral geometry corpus.
