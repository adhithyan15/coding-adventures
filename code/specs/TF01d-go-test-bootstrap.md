# TF01d — Go Bootstrap Harness (L0), TFV, and Run Protocol

**Parent:** [TF01 — The Bootstrap Harness (L0), TFV, and the Run Protocol](TF01-bootstrap-harness.md), [TF00 — Portable Test Framework](TF00-portable-test-framework.md), [VER05d — Go Property-Based Testing Engine](VER05d-go-pbt-engine.md), [VER06e — Go Coverage-Guided Fuzz Engine](VER06e-go-fuzz-engine.md). Plan: [polyglot-testing-tooling](VER-BACKLOG.d/polyglot-testing-tooling.md), item `PT-GO-L0`.

**Status:** Draft (specs-first delivery).

This specification defines the Go implementation of the Level 0 bootstrap harness
(`TF01`) inside `code/packages/go/test-bootstrap`. It completes the Go lane's
foundational testing stack alongside the existing deterministic `prng`, `pbt`
([VER05d](VER05d-go-pbt-engine.md)), and `fuzz`
([VER06e](VER06e-go-fuzz-engine.md)) sub-packages while keeping **every
existing public export** of `prng`, `tfv`, `pbt`, and `fuzz` 100% backward
compatible and maintaining **zero third-party runtime dependencies**.

---

## 1. Architecture and Placement

Module: `code/packages/go/test-bootstrap`
(`github.com/adhithyan15/coding-adventures/code/packages/go/test-bootstrap`)

```text
  cmd/self-corpus-runner (CLI: --seed, --sabotage always-pass)
         │
         ▼
      harness  (Verdict, DeepEqual, ErrorIs, Suite, Ctx, RunMain, TAP v14,
         │      closed 15-ID vocabulary, L1 assertions, self-corpus evaluator)
         ├───────────────────────────┐
         ▼                           ▼
        tfv                         prng
  (typed Value AST,            (SplitMix64, Bounded, BoundedBig,
   ParseFile, Encode*,          FNV1a64, FNV1a64String,
   ValuesEqual, Validate)       SubSeed, ShuffleOrder)
         ▲                           ▲
         └────── pbt / fuzz ─────────┘
```

| Package | Role |
|---|---|
| `prng` | Existing `SplitMix64`, `Bounded`, `BoundedBig`, `FNV1a64`, `FNV1a64String`, `SubSeed`; adds `ShuffleOrder` (UTF-8 byte sort + SplitMix64 Fisher-Yates). |
| `tfv` | Existing `Validate` + `ErrInvalid`, `Header`, `MaxDepth`, `MaxIntDigits`, `MaxInputBytes`; adds typed `Value` AST, `Record`/`Field`, `ParseFile`, canonical `EncodeValue`/`EncodeRecord`/`EncodeFile`, `CanonicalF64Bits`, and `ValuesEqual`. |
| `harness` | Pure TF01 L0 verdict core, closed 15-ID failure vocabulary, `Suite`/`Ctx`/`RunOptions`/`RunMain` TAP v14 runner, Level 1 assertion helpers, and pure `test-bootstrap-v1` self-corpus evaluator. |
| `cmd/self-corpus-runner` | Standalone CLI reading `code/specs/fixtures/test-bootstrap-v1/cases.tfv` from the repository root and running it through `harness.RunMain`. |

### 1.1 Dependencies and Capabilities

- `go.mod` contains **zero** third-party dependencies (standard library only).
- Library packages (`prng`, `tfv`, `harness`, `pbt`, `fuzz`, `internal/corpusjson`)
  perform no filesystem, clock, network, or environment access (`RunMain` reads
  CLI arguments and writes TAP to `os.Stdout` / diagnostics to `os.Stderr`;
  `RunMainWithIO` takes explicit `args`, `stdout`, `stderr` for testing).
- `required_capabilities.json` remains `"capabilities": []`. Only test files and
  build/corpus CLI commands (`tools/covergate`, `cmd/self-corpus-runner`) read
  local files.

---

## 2. TFV v1 AST, Parser, Encoder, and Deep Equality (`tfv`)

### 2.1 Value Representation

`tfv.Value` is a tagged value covering all eight TFV v1 kinds (`Kind`):

| `Kind` | Go Storage / Representation | Notes |
|---|---|---|
| `KindNull` | — | `N` |
| `KindBool` | `bool` | `T` / `F` |
| `KindInt` | `*big.Int` | Canonical decimal integer, up to `MaxIntDigits` (1,000) digits excluding `-` |
| `KindF64` | `uint64` | Raw IEEE-754 bit pattern (`-0.0` and NaN payloads preserved) |
| `KindBytes` | `[]byte` | Defensive copy on construction and access |
| `KindText` | `string` | Valid UTF-8 |
| `KindList` | `[]Value` | Ordered elements; defensive copy on construction and access |
| `KindMap` | `[]Entry` | Ordered `(Key, Value)` pairs; no two keys deep-equal |

`Value` constructors (`Null`, `Bool`, `Int`, `Int64`, `Uint64`, `IntFromString`,
`F64Bits`, `F64`, `Bytes`, `Text`, `List`, `Map`, `NewMap`) and typed accessors
(`Kind`, `AsBool`, `AsInt`, `AsInt64`, `AsUint64`, `AsF64Bits`, `AsF64`,
`AsBytes`, `AsText`, `AsList`, `AsMap`) keep internal slices and `*big.Int`
values isolated from caller mutation.

### 2.2 Strict Parser (`ParseFile`) and Backward-Compatible `Validate`

`Validate(text string) error` delegates to `ParseFile(text string) ([]Record, error)`
so there is one strict parser implementation. Every parse rejection wraps
`ErrInvalid` (preserving `errors.Is(err, ErrInvalid)` and bounded error text via
token clipping) and reports a 1-based line number via `*ParseError`.

Enforced invariants (TF01 §2, §8.1):
- Maximum document size `MaxInputBytes` (1 MiB) and valid UTF-8 overall.
- Exact header line `tfv 1` (rejects BOM, empty document, `\r\n` header).
- Blank lines and `#` comment lines skipped after the header; line numbers still count them.
- Record lines reject any `\r`, leading/trailing/doubled spaces, tabs, or non-ASCII separators.
- Record IDs match `[A-Za-z0-9._/-]+` and must be unique across the file.
- Field names match `[a-z][a-z0-9_]*`, must be unique within a record, and preserve written order.
- Counts (`R<n>`, `L<n>`, `M<n>`) must be `0` or `[1-9][0-9]*` with no memory reserved from untrusted counts.
- Integers (`I<int>`) match `-?(0|[1-9][0-9]*)`, never `I-0`, with at most `MaxIntDigits` (1,000) digits excluding sign, parsed into `*big.Int`.
- Floats (`D<16 hex>`) require exactly 16 lowercase hex digits.
- Bytes (`X<hex>`) and text (`S<hex>`) require even-length lowercase hex; `S` additionally requires strict UTF-8 (`utf8.Valid`).
- Container nesting (`L`, `M`) is limited to `MaxDepth` (64), where the outermost container is depth 1 and depth 65 is rejected.
- Map entries reject any two keys that are `ValuesEqual` (including distinct NaN bit patterns, or maps with identical entries in different order).

### 2.3 Canonical Encoder (`EncodeValue`, `EncodeRecord`, `EncodeFile`)

- `EncodeValue(v Value) string` renders any `Value` into canonical TFV v1 tokens
  for diagnostics and failure messages (e.g. `expected I5, got I6`).
- `EncodeRecord(r Record) (string, error)` and `EncodeFile(records []Record) (string, error)`
  validate record IDs, field names, integer digit limits, UTF-8 validity,
  container depth `<= 64`, and unique map keys, reproducing accepted TFV v1
  record lines byte-for-byte.

### 2.4 Canonical IEEE-754 Equality and Deep Equality

`CanonicalF64Bits(bits uint64) uint64` maps every IEEE-754 NaN (`exponent == 0x7ff && mantissa != 0`)
to `CanonicalNaNBits` (`0x7ff8000000000000`) while leaving all other bit
patterns (`-0.0`, `+0.0`, `±Inf`, normals, subnormals) untouched.

`ValuesEqual(a, b Value) bool` implements TF01 §3.1:
- `Null` == `Null`
- `Bool` == `Bool`
- `Int`: `a.Cmp(b) == 0`
- `F64`: `CanonicalF64Bits(a) == CanonicalF64Bits(b)` (`-0.0 != +0.0`, every NaN == every NaN)
- `Bytes`: `bytes.Equal`; never equal to `Text`
- `Text`: exact string equality; never equal to `Bytes`
- `List`: same length and pairwise `ValuesEqual`
- `Map`: same length and a unique `ValuesEqual` key-value match in the other map for every entry (entry order ignored)
- Distinct kinds: always `false`

---

## 3. Deterministic Ordering and Sub-Seeds (`prng`)

`prng` already implements `SplitMix64`, `Bounded`, `FNV1a64`, `FNV1a64String`,
and `SubSeed(runSeed, id)` matching TF01 §5.1–§5.2. This specification adds:

```go
func ShuffleOrder(seed uint64, ids []string) []string
```

1. Copies `ids` into a fresh slice (inputs are never mutated).
2. Sorts by UTF-8 byte order (`sort.Strings`).
3. Runs Fisher-Yates from `i = len(order) - 1` down to `1`, swapping index `i`
   with `j = int(rng.Bounded(uint64(i + 1)))` using `prng.New(seed)`.

---

## 4. Closed 15-ID Failure Vocabulary & Verdict Core (`harness`)

### 4.1 Closed Failure Vocabulary

- `L0FailureIDs` (6 IDs):
  - `FailureNotDeepEqual = "not-deep-equal"`
  - `FailureNoError = "no-error"`
  - `FailureWrongError = "wrong-error"`
  - `FailurePanic = "panic"`
  - `FailureCorpusMismatch = "corpus-mismatch"`
  - `FailureCorpusMalformed = "corpus-malformed"`
- `RegisteredFailureIDs` (15 IDs): the 6 L0 IDs above plus the 4 PBT IDs
  (`property-counterexample`, `property-exhausted`, `property-timeout`,
  `property-panic`) and 5 fuzz IDs (`fuzz-crash`, `fuzz-timeout`, `fuzz-oom`,
  `fuzz-leak`, `fuzz-panic`).
- `IsL0FailureID(id string) bool` and `IsRegisteredFailureID(id string) bool`.

### 4.2 Verdict Core

```go
type Verdict struct {
    Passed    bool
    FailureID string
    Message   string
}
```

- The zero value `Verdict{}` has `Passed == false` and an empty `FailureID`
  (fail-closed at the TAP serialization boundary if returned accidentally).
- `Pass() Verdict` and `Fail(failureID, message string) Verdict`.
- `DeepEqual(actual, expected tfv.Value) Verdict`: returns `Pass()` or
  `Fail(FailureNotDeepEqual, fmt.Sprintf("expected %s, got %s", tfv.EncodeValue(expected), tfv.EncodeValue(actual)))`.
- `ErrorIs(raised *string, expectedID string) Verdict`:
  - `raised == nil` -> `Fail(FailureNoError, fmt.Sprintf("expected error %s, none raised", strconv.Quote(expectedID)))`
  - `*raised != expectedID` -> `Fail(FailureWrongError, fmt.Sprintf("expected error %s, got %s", strconv.Quote(expectedID), strconv.Quote(*raised)))`
  - `*raised == expectedID` -> `Pass()`

---

## 5. Run Protocol, TAP v14, and Level 1 Assertions (`harness`)

### 5.1 CLI Arguments and Exit Codes

- `Lane = "go"`
- `UsageExit = 2`
- `RunOptions`: `Seed uint64`, `Sabotage bool`
- `ParseArgs(args []string) (RunOptions, error)`:
  - `--seed <decimal u64>`: ASCII digits only (`[0-9]+`), parsed as `uint64`; repeated `--seed` uses the last value.
  - `--sabotage always-pass`: enables sabotage mode; any other mode or missing value is rejected.
  - `--nocapture`: accepted and ignored for runner compatibility.
  - Any unknown flag or positional argument returns an error; `RunMain` prints
    usage to stderr, leaves stdout empty, and returns `UsageExit` (`2`).
- Exit codes from `RunMain`:
  - `0`: every test passed, no bail-out, and full TAP output written cleanly.
  - `1`: any test failed, any bail-out occurred, or any write/flush error occurred.
  - `2`: invalid CLI arguments.

### 5.2 `Suite`, `Ctx`, and TAP v14 Serialization Boundary

- `Suite.Add(id string, body func(*Ctx) Verdict)`:
  - Validates `id` against `[A-Za-z0-9._/-]+` and uniqueness; registration
    errors are recorded and emitted as `Bail out! <reason>` before any plan or
    test executes.
- When registration succeeds:
  1. Emit header:
     ```tap
     TAP version 14
     # tf-lane: go
     # tf-seed: <seed>
     ```
  2. Sort and shuffle test IDs via `prng.ShuffleOrder(opts.Seed, ids)`.
  3. Write `1..<N>\n` and immediately flush (if the writer implements `Flush() error`),
     propagating any I/O error before running any test.
  4. For each test at 1-based index `number`:
     - Construct `Ctx{seed: prng.SubSeed(opts.Seed, id), sabotage: opts.Sabotage}`.
     - Invoke `body(ctx)` inside a panic/Goexit recovery guard. Any recovered
       panic or abnormal `runtime.Goexit()` produces `Fail(FailurePanic, "the test panicked")`
       without copying the panic payload into TAP.
     - On `Pass()`: increment `summary.Passed` and write `ok <number> - <id>\n`.
     - On `!Passed`: check `IsRegisteredFailureID(verdict.FailureID)` at the
       serialization boundary **before** printing `not ok` or YAML. If
       unregistered, emit `Bail out! invalid failure id\n`, set
       `summary.Bailed = true`, stop the run immediately without printing the
       offending ID or message, and retain prior counts. Otherwise increment
       `summary.Failed` and emit:
       ```tap
       not ok <number> - <id>
         ---
         failure_id: "..."
         message: "..."
         ...
       ```
       with YAML double-quoted scalars escaping quotes, backslashes, `\n`, `\r`,
       `\t`, all Unicode control characters, `U+2028`, `U+2029`, and `U+FEFF`.

### 5.3 Sabotage Mode

Under `Ctx` with `Sabotage == true`, `ctx.DeepEqual` and `ctx.ErrorIs` return
`Pass()`. `ctx.Seed()`, panics, explicit `Fail(...)`, and the serialization
boundary's unregistered-failure-ID bail-out are unaffected.

### 5.4 Level 1 Assertion Helpers

`harness` provides concise Level 1 assertion helpers built over `Verdict` and
the closed failure vocabulary (never emitting unregistered failure IDs):
- `AssertTrue(cond bool, msg string) Verdict`
- `AssertFalse(cond bool, msg string) Verdict`
- `AssertEqual(actual, expected tfv.Value) Verdict`
- `AssertNotEqual(actual, unexpected tfv.Value) Verdict`
- `AssertBytesEqual(actual, expected []byte) Verdict`
- `AssertContains(haystack, needle string) Verdict`
- `AssertCloseTo(actual, expected, tolerance float64) Verdict`
- `AssertLen[T any](items []T, want int) Verdict`
- `AssertNilErr(err error) Verdict`, `AssertErr(err error) Verdict`, `AssertErrIs(err, target error) Verdict`
- `AssertPanics(fn func()) Verdict`, `AssertNoPanic(fn func()) Verdict`
- `Require(t testing.TB, v Verdict)` adapter for `go test` suites.

---

## 6. Self-Corpus Evaluator and CLI (`cmd/self-corpus-runner`)

- `harness.CheckSelfCorpusRecord(ctx *Ctx, record tfv.Record) Verdict` evaluates
  all eight `test-bootstrap-v1` operations (`deep_equal`, `error_is`,
  `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`,
  `tfv_reject`), returning `FailureCorpusMismatch` on disagreement and
  `FailureCorpusMalformed` on missing/mis-typed fields or unknown `op`.
- `harness.BuildSelfCorpusSuite(records []tfv.Record) *Suite` registers every
  record in `Suite`.
- `cmd/self-corpus-runner` locates `code/specs/fixtures/test-bootstrap-v1/cases.tfv`
  relative to the repository root, parses it with `tfv.ParseFile`, and executes
  it via `harness.RunMain`:
  - Normal run: all 85 cases report `ok`, exiting `0`.
  - Sabotage run (`--sabotage always-pass`): verified externally via
    `code/scripts/warrant_negctl.py` in both `BUILD` and `BUILD_windows`.

---

## 7. Build, Coverage, and Build-Tool Integration

- `BUILD` and `BUILD_windows` declare `# needs-toolchain: python`, run `go vet ./...`,
  run `go test -count=1 ./tools/... ./cmd/...`, run `go test -count=1 -coverprofile=coverage.out ./prng ./pbt ./tfv ./fuzz ./internal/... ./harness`,
  enforce `95%` per-package coverage via `tools/covergate`, run
  `go run ./cmd/self-corpus-runner`, and verify sabotage mode via
  `code/scripts/warrant_negctl.py`.
- `code/programs/go/build-tool/repository_inputs.go` registers `go/test-bootstrap`
  for `isTestBootstrapInput` (`testBootstrapPaths`) alongside `rust/test-bootstrap`.
