# Changelog

## [Unreleased]

- Migrate the tests (including the external canonical fixture replay adapter under
  `code/specs/fixtures/historical-unix-v1/test-adapters/kotlin/`) off JUnit 5 / `kotlin.test` and Jackson onto
  `kotlin/test-bootstrap` TAP v14 with a test-private `Check.kt` and a `FixtureNode.kt` decoder over the in-repo
  `java/json-value` package. Every case and assertion is preserved. The test sources have no
  coverage gate (the package never had one). `BUILD` and `BUILD_windows` declare `# build-tool: deps=`
  and `BUILD` takes the shared `jvm-test-bootstrap` lock.

## 0.2.0

- Publish reusable in-memory components without a command-line entrypoint.
- Move canonical fixture replay into external test-only source and declare an
  empty capability profile for the library.

## 0.1.0

- Add reusable filesystem, descriptor table, kernel, Gradle CLI and HOS00 tests.
