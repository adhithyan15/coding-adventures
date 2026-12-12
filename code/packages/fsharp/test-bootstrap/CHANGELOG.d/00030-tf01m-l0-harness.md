## 0.3.0

- Adds full TF01 Level 0 conformance and Level 1 assertions (`code/specs/TF01m-fsharp-test-bootstrap.md`)
  while preserving 100% backward compatibility with all existing `VER05l` PBT and `VER06m` Fuzz exports.
- `CodingAdventures.TestBootstrap.FSharp.Tfv` (`Tfv.fs`): typed F# discriminated union `TfvValue`,
  `TfvRecord`, `InvalidTfvException` (aliased to `CodingAdventures.TestBootstrap.Tfv.InvalidTfvException`),
  and `Tfv` module (`parseFile`, `validate`, `isValid`, `encode`, `encodeRecord`, `encodeFile`,
  `canonicalF64Bits`, `f64Equals`, `valuesEqual`, `fromObj` handling F# `option`, tuples via `ITuple`,
  `Map`, `list`, `Set`, unsigned integers, and `bigint`) delegating bit-exact parsing, encoding, and
  deep equality to `csharp/test-bootstrap`.
- `CodingAdventures.TestBootstrap.FSharp.L0` (`L0.fs`, `Expect.fs`, `SelfCorpus.fs`):
  - `Prng`: `SplitMix64`, `fnv1a64`, `fnv1a64Text`, `subSeed`, `shuffleOrder` (UTF-8 byte-ordered).
  - `FailureId`: closed 15-ID failure vocabulary and `isRegistered` boundary predicate.
  - `Verdict`, `Ctx`, `RunOptions`, `Suite` (`Harness` alias, `# tf-lane: fsharp`, upfront flushed `1..N`,
    recoverable-exception containment excluding `OutOfMemoryException`, serialization-boundary bail-out on
    unregistered failure IDs, YAML double-quoted scalar escaping), `L0Runner`, and declarative F# DSL
    (`suite`, `test`, `unitTest`, `group`, `beforeEach`, `afterEach`, `skip`, `todo`, `todoCheck`, `runMain`).
  - Level 1 `expect` / `expectThrown` / `Expect` pipe-friendly & fluent matchers (`not_`, `toBe`, `toBeSameAs`,
    `toEqual`, `toDeepEqual`, `toBeTrue`, `toBeFalse`, `toBeNull`, `toBeNotNull`, `toBeSome`, `toBeNone`,
    `toBeNaN`, `toBeGreaterThan`, `toBeGreaterThanOrEqual`, `toBeLessThan`, `toBeLessThanOrEqual`,
    `toBeCloseTo`, `toContain`, `toHaveLength`, `toBeInstanceOf`, `toThrow`, `toThrowType`, `toThrowMessage`).
  - `SelfCorpus`: pure in-memory evaluator for all 85 cases across 8 ops of `test-bootstrap-v1/cases.tfv`.
- `cli/CodingAdventures.TestBootstrap.FSharp.Cli.fsproj`: standalone self-corpus CLI replaying all 85 cases
  with `--seed` and `--sabotage always-pass`, kept outside the library Coverlet boundary.
- `BUILD` / `BUILD_windows`: declares `# needs-toolchain: python` and `# build-tool: deps=csharp/test-bootstrap`,
  enforces `>= 95%` Coverlet line coverage, runs the standalone CLI, verifies `--sabotage always-pass` via
  `warrant_negctl.py`, and runs `bootstrap_harness_conformance.py`.
- Build tool: `fsharp/test-bootstrap` is registered under `isTestBootstrapInput` in `repository_inputs.go`.
