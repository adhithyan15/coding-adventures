# Changelog

## [Unreleased]

### Changed

- Migrate the test suite off JUnit 5 / `kotlin.test` and Jackson onto `kotlin/test-bootstrap` (`Suite`, `L0Runner`, TAP v14) with a small test-private `Check.kt` (assert* helpers on `expect`) and a test-private `Node.kt` that decodes the shared JSON fixtures with the in-repo `java/json-value` package; every case and assertion is preserved (the test-bootstrap TAP plan has at least as many cases as the JUnit/Jackson run had). `jackson-databind`, JUnit 5 and `kotlin.test` are no longer test dependencies; Maven Central is still needed for the Kotlin plugin/stdlib and JaCoCo. Keeps the 95% JaCoCo line coverage gate, now attached to the `runTests` JavaExec task. `BUILD` and `BUILD_windows` declare `# build-tool: deps=` for `kotlin/test-bootstrap` and the `java/json-value` chain, and `BUILD` takes the shared `jvm-test-bootstrap` lock. Serialized projections are rendered by a test-private `JsonText`. The dynamic-test factory is one TAP case per fixture row plus a `portableConformanceFixtureShape` case holding its count guards.

## 0.1.0

- Add bounded generic RFC 5280 Extension decoding over Kotlin DER ASN.1.
- Cover all 48 language-neutral conformance cases, retry behavior, local
  offsets, shared work budgets, opaque values, and redacted failures.
- Add Kotlin warnings-as-errors, 95 percent line coverage, build fronts, and
  empty-capability metadata.
