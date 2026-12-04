## 0.2.0 - TF01o Level 0 bootstrap harness and Level 1 matchers

Implemented the Haskell lane of the TF01 Level 0 bootstrap harness and Level 1
matchers in `code/packages/haskell/test-bootstrap` (spec:
`code/specs/TF01o-haskell-test-bootstrap.md`), keeping zero Hackage runtime
dependencies (GHC boot libraries only) and 100% compatibility with the existing
VER05n PBT engine and `pbt-v1` conformance suite.

### Added
- `Prng`: pure `stepU64`, `stepBounded`, and UTF-8 byte-ordered SplitMix64
  `shuffleOrder` matching the TF01 §5.1–5.2 reference.
- `Tfv`: typed `TfvValue` / `TfvRecord` AST, strict `parseFile` / `parseFileText`,
  canonical `encodeValue` / `encodeRecord` / `encodeFile`, IEEE-754 bit operations
  (`canonicalF64Bits`, `doubleToF64Bits`, `f64BitsToDouble`, `f64Equals` via
  `GHC.Float.castDoubleToWord64`/`castWord64ToDouble`), and TF01 §3.1 `valuesEqual`
  (`NaN == NaN`, `-0.0 /= +0.0`, distinct `Bytes` vs `Text`, order-insensitive maps).
- `L0.Verdict`: closed 15-ID failure vocabulary (`isRegisteredFailureId`: 6 L0 +
  4 PBT + 5 Fuzz), `Verdict` (`Pass | Fail`), and pure `deepEqual` / `errorIs`.
- `L0.Harness`: deterministic `Suite` / `Ctx` / `runSuite*` / `runMain*` TAP v14
  runner with upfront flushed `1..N`, synchronous `SomeException` panic containment
  (rethrowing `SomeAsyncException`, never leaking exception text), YAML 1.2
  escaping (`yamlQuote`), serialization-boundary `Bail out! invalid failure id`,
  and `--seed` / `--sabotage always-pass` / `--nocapture` CLI flags (exit 2 on
  usage errors).
- `L0.Expect`: Level 1 `expect` / `not_` matchers (`toBe`, `toBeF64`, `toEqual`,
  `toBeTrue`, `toBeFalse`, `toBeNothing`/`toBeNull`, `toBeJust`, `toBeLeft`,
  `toBeRight`, `toBeNaN`, ordering, `toBeCloseTo`, `toContain*`, `toHaveLength`,
  `toThrow*`).
- `L0.SelfCorpus` & `self-corpus-runner`: pure 85-case `test-bootstrap-v1`
  evaluator and standalone executable replaying `cases.tfv` with `warrant_negctl.py`
  sabotage verification in both `BUILD` and `BUILD_windows` (`# needs-toolchain: python`).
- Build-tool registration for `haskell/test-bootstrap` under `isTestBootstrapInput`
  in `code/programs/go/build-tool/repository_inputs.go` and updated Go unit tests.

### Verification
- `cabal test all --enable-coverage`: both `pbt-v1-conformance` (25/25) and `spec`
  (unit, L0 contracts, Level 1 matchers, 85-case `test-bootstrap-v1` replay,
  hazards, negative controls) pass; HPC total coverage 96% of expressions
  (8368/8699) and 96% of alternatives (738/764).
