## 0.3.0

- Implement TF01 Level 0 bootstrap harness (`TF01l`):
  - Typed `TfvValue` AST, `TfvRecord`, strict `Tfv.parseFile`, canonical `Tfv.encodeValue` / `encodeRecord` / `encodeFile`, `Tfv.toValue`, and bit-exact IEEE-754 float64 helpers (`doubleToF64Bits`, `f64BitsToDouble`, `f64BitsToBigEndianBytes`, `bigEndianBytesToF64Bits`, `canonicalF64`, `f64Equals`, `valuesEqual`).
  - `SplitMix64.boundedStrict` and UTF-8 byte-ordered `shuffleOrder` in `SplitMix64.swift`.
  - Closed 15-ID failure vocabulary (`BootstrapFailureIds`, `isRegisteredFailureId`), `Harness` (`lane = "swift"`, `Verdict`, `Ctx`, `Suite`, `Options`, `Outcome`, `Summary`, `parseArgs`, `yamlQuote`, `runMain`, `do/catch` panic containment, upfront flushed `1..N` plan, serialization-boundary `Bail out! invalid failure id`).
  - Level 1 `expect(...)` / `expectThrown(...)` assertion matchers (`Matchers.swift`) with `.not` inversion.
  - Pure 85-case `test-bootstrap-v1` evaluator (`SelfCorpus`) and standalone `self-corpus-runner` executable target supporting `--seed` and `--sabotage always-pass`.
  - Added `TfvAstTests`, `L0ContractsTests`, `MatchersTests`, `SelfCorpusTests`, updated `BUILD`/`BUILD_windows` with `# needs-toolchain: python` and `warrant_negctl.py`, and registered `swift/test-bootstrap` under `testBootstrapPaths` in `build-tool`.
