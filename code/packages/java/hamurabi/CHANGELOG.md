# Changelog

All notable changes to the `java/hamurabi` package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed
- Migrated unit and corpus conformance tests from JUnit 5 to zero-dependency `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`) emitting TAP v14 output and wired `java/test-bootstrap` in `BUILD`, `BUILD_windows`, and `settings.gradle.kts`.

## 0.1.0 — 2026-11-15

### Added
- Initial release of Java 21 `hamurabi` package.
- Pure immutable domain records: `HamurabiState`, `TurnOrder`, `GameStatus`, `Rating`, `HamurabiError`, and `Result`.
- Core simulation engine in `Hamurabi`:
  - `newGame(seed)`: PCG32 deterministic setup with stream 54 (`rngInc = 109`) and Year 1 land price draw `[17, 26]`.
  - `validateOrder(state, order)`: 8-step canonical constraint checking with integer overflow guards.
  - `stepYear(state, order)`: two-phase state transition (validation followed by 6-step PRNG draw sequence).
  - `formatReport(state)`: authentic 1970s mainframe teletype report formatter.
- Conformance test suite parsing `code/specs/fixtures/hamurabi-v1/cases.txt` across all 31 test cases.
- Zero-capability declaration in `required_capabilities.json`.
