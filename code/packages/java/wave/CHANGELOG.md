# Changelog — wave (Java)

## Unreleased

### Changed
- Migrated test suite from JUnit 5 to zero-dependency `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`) emitting TAP v14 output.
- Wired `java/test-bootstrap` in `BUILD`, `BUILD_windows`, and `settings.gradle.kts`.
- Enforce finite construction, angular-frequency overflow, and finite-time
  validation required by PHY01.
- Use the local composite-build `trig` dependency with reduced time and phase.
- Cover zero-amplitude, maximum-finite, and minimum-subnormal boundaries.

## [0.1.0] — 2026-04-04

### Added
- Initial implementation: Wave class with amplitude, frequency, phase.
- Derived properties: period, angularFrequency.
- evaluate(t) for displacement computation.
- Input validation.
