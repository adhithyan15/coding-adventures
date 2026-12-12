# Changelog

## 0.2.0 - 2026-12-01

- Migrate test suite from JUnit 5 / `kotlin.test` to zero-dependency `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `expect`) emitting TAP v14 output while keeping JaCoCo attached to `runTests`.
- Wire `kotlin/test-bootstrap` in `BUILD`, `BUILD_windows`, `build.gradle.kts`, and `settings.gradle.kts`.

## 0.1.0 - 2026-08-26

- Add the zero-dependency CBR01 Kotlin value model, checked canonical encoder,
  and strict decoder.
- Enforce the portable depth and output limits, atomic checked append,
  deterministic map ordering, duplicate rejection, strict UTF-8, and stable
  payload-blind errors.
- Reject malformed host UTF-16 instead of replacement-encoding it, and
  preflight UTF-8 plus accumulated map-key storage against the output bound.
- Consume all 55 language-neutral vectors with exact byte assertions and a
  95% line-coverage gate.
