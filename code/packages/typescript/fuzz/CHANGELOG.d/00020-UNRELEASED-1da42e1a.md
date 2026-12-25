## [Unreleased]

### Changed
- `bitFlip` and `byteFlip` throw `RangeError` unless `count` is a non-negative
  safe integer, and apply wrapped windows by parity (#22716).
- `fuzzTarget` throws `TypeError` for a status outside `pass`, `crash`,
  `timeout` and `oom`, which was silently ignored.
- `npm test` now runs the per-file coverage gate, as `BUILD` does.

### Fixed
- `fuzzTarget` dropped `timeout` and `oom` outcomes, so a target that always
  timed out looked clean. `FuzzReport` now has `triage` and `mutation` ledgers,
  `clean` and `usedFallbackSeed` (VER06b §9.1).
- A huge flip `count` effectively hung `bitFlip` and `byteFlip`.
- A newline or `#` in an argument could forge a line or directive in
  `formatTapFailure`; so could a non-string that brought its own `replace`.
- `bitFlip` and `byteFlip` accepted fractional, negative or non-finite offsets
  and gave wrong results; they now throw `RangeError`.
- A crash record shared the target's `frames` array.
- `baseEnergy: NaN` or a string made `fuzzTarget` spin forever.
  `maxIterations` (0 to 100,000), `maxInputLen` (0 to 1,048,576) and
  `baseEnergy` (0 to 65,536) are now checked before the first target call
  (VER06b §9.0).
- Distinct crash signatures grew without limit and were searched linearly. At
  most 1,024 are kept, looked up in a `Map`; the rest are counted in
  `unrecordedCrashOutcomes` (VER06b §9.2).
- A missing or unreadable conformance fixture now fails the test run.

### Added
- A per-file coverage gate in `BUILD` and `BUILD_windows`: at least 95% of lines
  and 95% of branches for every file in `src/` (#22596), with edge-case tests.

### Fixed
- `fuzzTarget` wrote one crash record per crashing initial seed, even when the
  seeds shared a signature. There is now one record per signature, counting
  `hits` and keeping the shortest input (VER06 §5.2).

