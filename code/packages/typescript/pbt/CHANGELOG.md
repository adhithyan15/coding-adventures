# Changelog

All notable changes to `@coding-adventures/pbt` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Build
- `BUILD`, `BUILD_windows` and `npm test` pass `--test-timeout=120000`, so a
  hung test fails the run instead of hanging CI (#22723).

### Security (#22723)
- The CI report no longer carries `repro-fnv`, an unkeyed FNV-1a digest from
  which a small counterexample could be recovered (VER05a §6.6). The message
  now ends after the step count.
- Every option is read only as an own property, so `Object.prototype` pollution
  cannot set `numTests` or `seed` or widen `maxShrinkSteps` (VER05a §6.5).
- A throwing `maxShrinkSteps` getter no longer makes `checkProperty` throw;
  shrinking runs with 1000.
- All options, `maxShrinkSteps` included, are read before the property runs,
  and the own-property check uses `Object.hasOwn` captured at load. Tests
  inject a fake record instead of patching globals (CI-S16).
- Documented the step-count channel and that `verdict.message` holds raw thrown
  text with `isCi: false` (VER05a §6.7, §6.8).

### Changed
- **CI mode is no longer read from the `CI` environment variable** (#22716).
  Pass `isCi` from your boundary. Only `isCi: false` discloses; an absent
  option now redacts, also on a developer machine (VER05a §6.1).
- `npm test` now runs the per-file coverage gate, as `BUILD` does.

### Fixed
- A thrown value whose prototype lookup, `message` or string conversion throws
  no longer escapes `checkProperty`; it returns a verdict.
- A shrinker's step count that is not a safe integer is reported as 0 instead
  of being printed (it was printed even in CI mode).
- `numTests` that is not a safe integer of at least 1 (for example `1.5`,
  `"5"`, `true`, `null` or `Infinity`, which did not terminate) now fails with
  `property-exhausted`.
- An inherited `isCi` (a polluted `Object.prototype`) could switch disclosure
  on; only an own property counts.
- The shrink step count is clamped to `[0, maxShrinkSteps]`.
- A missing or unreadable conformance fixture now fails the test run. It was
  read inside a `describe` body, whose throw `node --test` does not count.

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
