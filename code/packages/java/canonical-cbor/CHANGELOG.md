# Changelog

## [Unreleased]

- Migrate test suite from JUnit 5 to `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`) emitting TAP v14 while preserving the 95% JaCoCo line-coverage gate.
- Replace the Jackson test dependency with the in-repo `java/json-value` package (test-private `Node` wrapper); fixtures are decoded without any third-party JSON library, every case and assertion is preserved, and the JaCoCo gate is unchanged.

## 0.1.0 - 2026-08-26

- Add the zero-dependency CBR01 Java value model, checked canonical encoder,
  and strict decoder.
- Enforce the portable depth and output limits, atomic checked append,
  deterministic map ordering, duplicate rejection, strict UTF-8, and stable
  payload-blind errors.
- Reject malformed host UTF-16 instead of replacement-encoding it, and
  preflight UTF-8 plus accumulated map-key storage against the output bound.
- Consume all 55 language-neutral vectors with exact byte assertions and a
  95% line-coverage gate.
