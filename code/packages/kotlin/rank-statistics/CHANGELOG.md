# Changelog

## [Unreleased]

### Changed

- Migrate the test suite off JUnit 5 / `kotlin.test` and Jackson onto `kotlin/test-bootstrap` (`Suite`, `L0Runner`, TAP v14) with a small test-private `Check.kt` (assert* helpers on `expect`) and a test-private `Node.kt` that decodes the shared JSON fixtures with the in-repo `java/json-value` package; every case and assertion is preserved (the test-bootstrap TAP plan has at least as many cases as the JUnit/Jackson run had). `jackson-databind`, JUnit 5 and `kotlin.test` are no longer test dependencies; Maven Central is still needed for the Kotlin plugin/stdlib and JaCoCo. Keeps the 95% JaCoCo instruction coverage gate, now attached to the `runTests` JavaExec task. `BUILD` and `BUILD_windows` declare `# build-tool: deps=` for `kotlin/test-bootstrap` and the `java/json-value` chain, and `BUILD` takes the shared `jvm-test-bootstrap` lock.

## 0.1.0

- Add a non-mutating sample median and exact median interval.
- Pin exact cutoff endpoints for samples up to 10,000 observations.
- Declare the package's explicit pure-computation capability profile.
- Configure `kotlin.compiler.execution.strategy=in-process` and `kotlin.incremental=false` in `gradle.properties` so Kotlin Gradle Plugin 2.1.20 does not leave a background compile daemon holding output pipes open on Windows.
