## [Unreleased]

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

