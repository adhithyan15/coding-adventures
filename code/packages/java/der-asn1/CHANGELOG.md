# Changelog

## [Unreleased]

### Changed

- Migrate the test suite off JUnit 5 and Jackson onto `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14) and decode shared JSON fixtures with the in-repo `java/json-value` package through a small test-private `Node` wrapper; every case and assertion is preserved. `jackson-databind` and JUnit are no longer test dependencies; Maven Central is still needed only for JaCoCo. The fixture-shape assertions that used to run inside the dynamic-test factory are now their own `portableConformanceShape` case. Preserves the 95% JaCoCo line-coverage gate (now attached to the `runTests` task).

## 0.1.0

- Add bounded typed ASN.1 DER decoding over the Java DER TLV package.
- Cover all 122 language-neutral conformance cases and the 46 referenced DER
  TLV framing cases.
- Add Java 21 warning checks, 95 percent line coverage, build fronts, and
  empty-capability metadata.
