# Changelog

## [Unreleased]

- Migrate test suite from JUnit 5 to `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`) emitting TAP v14 while preserving the 95% JaCoCo line-coverage gate.
- Replace the Jackson test dependency with the in-repo `java/json-value` package (test-private `Node` wrapper); fixtures are decoded without any third-party JSON library, every case and assertion is preserved, and the JaCoCo gate is unchanged.

## 0.1.0 - 2026-09-20

- Add the portable, bounded DER TLV decoder and cursor.
- Consume all 54 language-neutral conformance cases.
- Enforce Java 21 warnings-as-errors and 95% JaCoCo line coverage.
