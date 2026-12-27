## [Unreleased]

### Added (#22723)
- `fuzzTarget` minimises retained crashes (VER06 §5.3) within a new
  `maxMinimizeCalls` budget (default 1000; 0 turns it off) and reports the
  calls in `FuzzReport.minimization`. A campaign that finds a crash now calls
  the target more often than before.
- `minimizeCrashingInput` takes an optional `maxCalls`.

### Build
- `BUILD`, `BUILD_windows` and `npm test` pass `--test-timeout=120000`, so a
  hung test fails the run instead of hanging CI (#22723).

### Security (#22723)
- Crash records are bounded: 64 frames, 256 code units per frame and `kind`,
  1 MiB of input per record and 32 MiB across records (`inputOmitted`).
  `crashSignature` now hashes the bounded details, so signatures of crashes
  beyond those caps differ from before (VER06b §9.2).
- The initial corpus must be an array of typed arrays within 1 MiB per seed and
  16 MiB in total; it is copied before the first target call.
- `kind` and frames must be strings in an array (`TypeError`). The array is only
  read (`length` once, each of the first 64 elements once) into a new plain
  array, so `Symbol.species` cannot substitute another object and escape the
  frame cap. Holes and unusable lengths are a `TypeError`.
- `crashSignature` joins by hand and uses the `TextEncoder` method captured at
  load.
- Initial seeds are copied once measured, so a resizable buffer cannot enlarge
  one later; the target receives the copies.
- The 32 MiB saved-input cap reads lengths with the typed-array intrinsic.
- `byteArithmetic` and `boundaryInsert` now throw `RangeError` for a negative,
  fractional or non-finite offset, as the flips do. **Breaking** for a caller
  that relied on negative offsets wrapping.
- A seed that is not a bigint or safe integer is a `RangeError` naming `seed`,
  instead of BigInt's own error or a silent conversion.
- `formatTapFailure` works with a character loop and intrinsics captured at
  load, so a target that patches `replace` or `RegExp` cannot defeat it.
- The captured built-ins are one frozen record passed to the code that uses
  them; tests inject a fake record instead of patching globals (CI-S16).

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

