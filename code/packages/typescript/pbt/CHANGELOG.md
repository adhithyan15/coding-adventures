# Changelog

All notable changes to `@coding-adventures/pbt` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- A per-file coverage gate in `BUILD` and `BUILD_windows`: at least 95% of lines
  and 95% of branches for every file in `src/` (#22596), with edge-case tests.

### Fixed
- `checkProperty` passed vacuously when `numTests` was 0, negative, below 1 or
  `NaN`; it now fails with `property-exhausted` (VER05 §7.1).
- A shrinker's result was reported as the counterexample without checking it. It
  is now re-run against the property; if it passes or throws, the original
  counterexample is reported with 0 shrink steps (VER05 §7.1).
- CI mode redacted the counterexample but printed the text of a thrown error,
  which can quote the input. Panic and generator messages are now redacted in CI
  mode (VER05 §5.2).
- Reporting a cyclic value with no prototype threw a `TypeError` instead of
  returning a verdict.

## [0.1.0] - 2026-11-08

### Added
- Standalone extraction of the TypeScript Level 2 Property-Based Testing engine (VER05).
- Zero runtime dependencies (`"dependencies": {}`).
- SplitMix64 64-bit deterministic PRNG with uniform bounded sampling and FNV-1a 64-bit hash.
- Monadic generator algebra (`Gen<T>`) supporting `map`, `filter`, `flatMap`, `list`, `oneOf`, `tuple`, `constant`, `integer`, `bytes`, `bool`, `u8`, `u64`.
- Integrated shrinkers: `shrinkInt`, `shrinkList`, and `shrinkBytes`.
- Deterministic replay verification via `simulateReplay`.
- Privacy-preserving failure reporting for CI environments with FNV-1a counterexample hashing.
- Full conformance to all 25 canonical test vectors in `code/fixtures/pbt-v1/cases.json`.
