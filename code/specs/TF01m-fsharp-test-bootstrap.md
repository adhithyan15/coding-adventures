# TF01m — F# Bootstrap Harness (L0), TFV v1 AST, and Level 1 Matchers

**Status:** Draft (specs-first delivery under TF00, TF01, and VER00 §7.1).

**Parent:**
- [TF00 — Portable Test Framework](TF00-portable-test-framework.md)
- [TF01 — The bootstrap harness (L0), TFV, and the run protocol](TF01-bootstrap-harness.md)
- [TF01h — C# Bootstrap Harness (L0), TFV v1 AST, and Run Protocol](TF01h-csharp-test-bootstrap.md) (the C# engine this binds)
- [TF01g — Kotlin Bootstrap Harness (L0) & Zero-Dependency Test Runner](TF01g-kotlin-test-bootstrap.md) (the binding pattern this follows)
- [VER00 — Verified Shipping Program](VER00-verified-shipping-program.md) (§2.1, §5, §7.1, §7.3)
- [VER05l — F# Property-Based Testing Binding](VER05l-fsharp-pbt-binding.md)
- [VER06m — F# Coverage-Guided Fuzz Binding](VER06m-fsharp-fuzz-binding.md)
- `code/specs/fixtures/test-bootstrap-v1/` (`cases.json`, `cases.tfv`)

Plan: [polyglot-testing-tooling](VER-BACKLOG.d/polyglot-testing-tooling.md), item `PT-FS-L0`.

---

## 1. Motivation and Boundary

`code/packages/fsharp/test-bootstrap` already hosts the F# bindings for the Level 2 property-based testing engine (`VER05l`) and Level 2 coverage-guided fuzz engine (`VER06m`), reusing the C# engine at `code/packages/csharp/test-bootstrap` via a `ProjectReference` (`../../csharp/test-bootstrap/CodingAdventures.TestBootstrap.csproj`). Previously, it lacked the **Level 0 bootstrap harness** of TF01 and **Level 1 `expect` matchers**: typed F# TFV v1 AST/parser/encoder wrappers, canonical IEEE-754 float64 bit equality, `shuffleOrder`, the closed 15-ID failure vocabulary, `Verdict`/`Ctx`/`Suite` (`Harness` with `Lane = "fsharp"`)/`runMain` TAP v14 run protocol, idiomatic F# test DSL (`suite`, `test`, `unitTest`, `group`, `beforeEach`, `afterEach`, `skip`, `todo`), Level 1 `expect` matchers (`toBe`, `toEqual`, `toBeSome`, `toBeNone`, `toThrow`, `not_`, etc.), and the 85-case `test-bootstrap-v1` `SelfCorpus` and standalone CLI runner with `--sabotage always-pass`.

This specification completes TF01 Level 0 + Level 1 conformance in `code/packages/fsharp/test-bootstrap` with these constraints:

1. **Zero Third-Party Runtime Dependencies:** Only FSharp.Core / .NET 9 BCL and the sibling `code/packages/csharp/test-bootstrap` (`CodingAdventures.TestBootstrap.csproj`, which itself has zero external runtime dependencies). `xunit` and `coverlet` remain test-project-only dependencies.
2. **Bind Pure Primitives, Own the F# Runner & Surface:** Following `VER05l` §1, `VER06m` §1, and `TF01g` §1, F# compiles to the same CIL and shares the .NET runtime with C# (`csharp/test-bootstrap` is never copied or modified) for the bit-exact SplitMix64 PRNG, FNV-1a 64 hash, TFV v1 strict parser/encoder, canonical IEEE-754 f64 bit operations, deep equality, argument parser, YAML scalar quoting, and closed failure-ID table. F# owns:
   - idiomatic F# discriminated unions (`TfvValue`, `Verdict`, `TestItem`), `uint64` PRNG/seed surfaces, and `Tfv.fromObj` (handling F# `option<'T>`, tuples of any arity via `ITuple`, `Map<'K, 'V>`, `list<'T>`, `Set<'T>`, unsigned integers, `bigint`, and sequences);
   - its own `Suite` / `Harness` (`Lane = "fsharp"`), `Ctx`, `RunOptions`, `L0Runner.runMain`, and declarative F# DSL (`suite`, `test`, `unitTest`, `group`, `beforeEach`, `afterEach`, `skip`, `todo`);
   - Level 1 fluent + pipe-friendly matchers `expect` and `expectThrown` (`Expectation<'T>`, `Expect`, `BootstrapAssertionError` aliased to `AssertionFailedException`);
   - an independent `SelfCorpus` evaluator (replaying all 85 `test-bootstrap-v1` cases exclusively through the F# L0/TFV surface, never calling C#'s `SelfCorpus.BuildSuite`) and standalone CLI project `cli/CodingAdventures.TestBootstrap.FSharp.Cli.fsproj`.
3. **100% Backward Compatibility:** All existing public types and functions in `CodingAdventures.TestBootstrap.FSharp` (`TestBootstrap.fs`) and `CodingAdventures.TestBootstrap.FSharp.Fuzzing` (`Fuzz.fs`) remain intact and passing. TFV and L0 symbols live in `CodingAdventures.TestBootstrap.FSharp.Tfv` and `CodingAdventures.TestBootstrap.FSharp.L0` so PBT's `Verdict`, `FailureId`, `Options`, and `Seed` keep their existing names without collision.
4. **Pure Library Core:** The TFV wrapper, verdict core, `Suite`/`Harness`, `L0Runner`, `Expect`, and `SelfCorpus` perform no filesystem, network, process, environment, or clock I/O. Only `cli/Program.fs` and unit tests locate and read `code/specs/fixtures/test-bootstrap-v1/cases.tfv` from the repository checkout. `required_capabilities.json` retains `"capabilities": []`.
5. **Clean Coverlet Boundary:** The standalone self-corpus CLI lives in `cli/CodingAdventures.TestBootstrap.FSharp.Cli.fsproj` (not included in the library `.fsproj` and not referenced by the test `.fsproj`), so Coverlet measures `CodingAdventures.TestBootstrap.FSharp` directly against the 95% line-coverage threshold.

---

## 2. Package Architecture

Package root: `code/packages/fsharp/test-bootstrap`.

```text
code/packages/fsharp/test-bootstrap/
  ├── BUILD                                      # # needs-toolchain: python, # build-tool: deps=csharp/test-bootstrap
  ├── BUILD_windows                              # Windows parity recipe
  ├── CodingAdventures.TestBootstrap.FSharp.fsproj # Library (net9.0, zero external runtime deps)
  ├── required_capabilities.json                 # capabilities: []
  ├── README.md
  ├── CHANGELOG.d/
  ├── Tfv.fs                                     # Namespace ...FSharp.Tfv: DU TfvValue, TfvRecord, Tfv module
  ├── L0.fs                                      # Namespace ...FSharp.L0: Prng, FailureId, Verdict, RunOptions, Ctx, Suite/Harness, DSL, L0Runner
  ├── Expect.fs                                  # Namespace ...FSharp.L0: expect, expectThrown, Expectation<'T>, Expect module
  ├── SelfCorpus.fs                              # Namespace ...FSharp.L0: pure 85-case test-bootstrap-v1 evaluator
  ├── TestBootstrap.fs                           # Existing VER05l PBT binding (unchanged)
  ├── Fuzz.fs                                    # Existing VER06m Fuzz binding (unchanged)
  ├── cli/
  │   ├── CodingAdventures.TestBootstrap.FSharp.Cli.fsproj
  │   └── Program.fs                             # Standalone CLI replaying cases.tfv (--seed, --sabotage always-pass)
  └── tests/CodingAdventures.TestBootstrap.FSharp.Tests/
      ├── ...                                    # Existing PBT & Fuzz tests (unchanged)
      ├── TfvTests.fs                            # TFV AST, strict parser, encoder round-trip, canonical f64, valuesEqual, fromObj, limits
      ├── L0ContractsTests.fs                    # Failure IDs, TAP v14 (# tf-lane: fsharp), upfront flush, bail-out, DSL, hooks, skip/todo, panic containment, CLI args, I/O errors
      ├── ExpectTests.fs                         # Level 1 matcher unit tests (pipe & fluent, option, tuples, unsigned, exceptions)
      └── SelfCorpusTests.fs                     # 85-case corpus replay, --sabotage always-pass set-equality, malformed/mismatch, L0 seams
```

---

## 3. PRNG Extensions (`CodingAdventures.TestBootstrap.FSharp.L0.Prng`)

Delegating to `CodingAdventures.TestBootstrap.Prng.SplitMix64` (preserving exact bit patterns and unsigned UTF-8 ordering):
- `type SplitMix64(seed: uint64)` exposing `NextU64 () : uint64`, `Bounded (n: uint64) : uint64`, `BoundedBig (span: bigint) : bigint`.
- `fnv1a64 (data: byte[]) : uint64` — FNV-1a 64-bit hash.
- `fnv1a64Text (text: string) : uint64` — FNV-1a 64-bit hash over UTF-8 bytes of `text`.
- `subSeed (runSeed: uint64) (id: string) : uint64` — first output of `SplitMix64(runSeed ^^^ fnv1a64(utf8(id)))`.
- `shuffleOrder (runSeed: uint64) (ids: string seq) : string list` — delegates to `SplitMix64.ShuffleOrder`:
  1. Sorts a copy of `ids` by **unsigned UTF-8 byte order** (never UTF-16 `String.CompareOrdinal`).
  2. Shuffles with Fisher–Yates from `i = n - 1` down to `1` using `Bounded(uint64 (i + 1))`.
  3. Returns an immutable F# `string list`.

---

## 4. TFV v1 Typed AST, Strict Parser, Encoder, and Equality (`CodingAdventures.TestBootstrap.FSharp.Tfv`)

### 4.1 Typed Value AST (`TfvValue`)

`TfvValue` is an F# discriminated union (`[<RequireQualifiedAccess>]`):
- `Null` (`N`)
- `Bool of bool` (`T` / `F`)
- `Int of bigint` (`I<int>`, validated against `Tfv.maxIntDigits = 1000` decimal digits, sign excluded, when converted or constructed via `Tfv.ofInt`)
- `F64 of uint64` (`D<16 lowercase hex>`, preserving `-0.0` `0x8000_0000_0000_0000UL` and distinct NaN payloads)
- `Bytes of byte[]` (`X<lowercase even hex>`, defensively copied via `Tfv.ofBytes` / `Tfv.asBytes`)
- `Text of string` (`S<lowercase even hex>`, strict UTF-8 validated via `Tfv.ofText`)
- `List of TfvValue list` (`L<n> ...`)
- `Map of (TfvValue * TfvValue) list` (`M<n> ...`, ordered key/value pairs; `Tfv.ofMap` and `Tfv.encode` reject duplicate keys under `Tfv.valuesEqual`)

`TfvField = { Name: string; Value: TfvValue }` and `TfvRecord = { Id: string; Fields: TfvField list }` with `record.Field(name: string) : TfvValue option`.

`InvalidTfvException` is aliased directly to `CodingAdventures.TestBootstrap.Tfv.InvalidTfvException`.

### 4.2 Strict Parser (`Tfv.parseFile`) and Validator (`Tfv.validate`)

`Tfv.parseFile (text: string) : TfvRecord list` delegates to `TfvCodec.ParseFile` and converts the resulting records to F# `TfvRecord list`, throwing `InvalidTfvException` on any violation of TF01 §2 and §8.1:
- Missing header, leading BOM (`U+FEFF`), CRLF header (`tfv 1\r`), empty input, or trailing `\r` on any record line (`#` comment lines skipped whole).
- Leading, trailing, or doubled spaces, tabs, or non-ASCII whitespace.
- Record ID `[A-Za-z0-9._/-]+`, unique across the file.
- Field name `[a-z][a-z0-9_]*`, unique within each record.
- `R<n>`, `L<n>`, `M<n>` canonical non-negative counts (`0` or `[1-9][0-9]*`, fitting `int`) without pre-allocating memory from untrusted counts.
- `I-?(0|[1-9][0-9]*)`, never `I-0` or `I007`, ASCII digits only, at most 1,000 digits.
- `D` with exactly 16 lowercase hex digits.
- `X` and `S` with even-length lowercase hex, and strict UTF-8 decoding on `S`.
- Container nesting depth `<= 64` (outermost container is depth 1; depth 65 rejected).
- Map key distinctness under `Tfv.valuesEqual` (two distinct NaN bit patterns in the same map are rejected as duplicate keys).
- No trailing tokens after a record's fields.

`Tfv.validate (text: string)` delegates to `TfvValidator.Validate` (retaining the `MaxInput = 1 <<< 20` guard) and `Tfv.isValid (text: string) : bool` returns `false` without throwing on invalid input.

### 4.3 Canonical Encoder & Deep Equality

- `Tfv.encode (value: TfvValue) : string` emits canonical TFV token notation (`N`, `T`, `F`, `I<int>`, `D<16 hex>`, `X<hex>`, `S<hex>`, `L<n> ...`, `M<n> ...`), round-tripping parsed records byte for byte.
- `Tfv.encodeRecord` and `Tfv.encodeFile` delegate to `TfvCodec.EncodeRecord` and `TfvCodec.EncodeFile`.
- `Tfv.canonicalF64Bits (bits: uint64) : uint64` delegates to `TfvCodec.CanonicalF64Bits` (collapsing every IEEE-754 NaN to `0x7ff8_0000_0000_0000UL`, leaving `-0.0`, `+0.0`, infinities, and all finite numbers unchanged).
- `Tfv.f64Equals (a: float) (b: float) : bool` compares `canonicalF64Bits` of raw IEEE-754 bits.
- `Tfv.valuesEqual (a: TfvValue) (b: TfvValue) : bool` delegates to `TfvCodec.ValuesEqual`.
- `Tfv.fromObj (value: obj) : TfvValue` converts `null` (including F# `None`), `TfvValue`, C# `CodingAdventures.TestBootstrap.Tfv.TfvValue`, `bool`, signed/unsigned integers (`sbyte`, `byte`, `int16`, `uint16`, `int`, `uint32`, `int64`, `uint64`, `bigint`), `float32`, `float`, `byte[]`, `ReadOnlyMemory<byte>`, `string`, F# `Some x`, tuples (`ITuple` of any arity as `TfvValue.List`), `IDictionary` (including F# `Map<'K, 'V>`), and `IEnumerable` (including F# `list`, `Set`, arrays, `seq`), depth-bounded to `Tfv.maxDepth = 64`.

---

## 5. Verdict Core & Closed 15-ID Failure Vocabulary (`CodingAdventures.TestBootstrap.FSharp.L0`)

### 5.1 `FailureId`

| Group | IDs | Count |
|---|---|---|
| L0 | `not-deep-equal`, `no-error`, `wrong-error`, `panic`, `corpus-mismatch`, `corpus-malformed` | 6 |
| PBT | `property-counterexample`, `property-exhausted`, `property-timeout`, `property-panic` | 4 |
| Fuzz | `fuzz-crash`, `fuzz-timeout`, `fuzz-oom`, `fuzz-leak`, `fuzz-panic` | 5 |

`FailureId.registered` exposes the immutable 15-element list in canonical order from `L0FailureIds.RegisteredFailureIds`. `FailureId.isRegistered (candidate: string) : bool` delegates to `L0FailureIds.IsRegisteredFailureId`.

### 5.2 `Verdict`

`Verdict` is an F# discriminated union:
```fsharp
type Verdict =
    | Pass
    | Fail of failureId: string * message: string
```
Constructing `Verdict.Fail` directly does **not** restrict `failureId` so that `Suite`/`L0Runner` can enforce the closed vocabulary at the TAP serialization boundary even for caller-constructed values.

Pure verdict functions (delegating to `CodingAdventures.TestBootstrap.L0.Verdict`):
- `Verdict.deepEqual (actual: TfvValue) (expected: TfvValue) : Verdict`
- `Verdict.errorIs (raised: string option) (expectedId: string) : Verdict`

---

## 6. Run Protocol (`Suite` / `Harness`, `Ctx`, `RunOptions`, `L0Runner`, and DSL)

1. **CLI Arguments (`RunOptions.tryParseArgs` / `RunOptions.parseArgs`)**:
   - Delegates directly to `CodingAdventures.TestBootstrap.L0.RunOptions`:
   - `--seed <decimal u64>`: ASCII digits `[0-9]+` only, parsed unsigned (`uint64`, leading zeros accepted; repeated `--seed` takes the last value; defaults to `0UL`).
   - `--sabotage always-pass`: enables sabotage mode; any other value or missing value is a usage error.
   - `--nocapture`: accepted and ignored for runner compatibility.
   - Any other flag or positional argument causes `L0Runner.runMain` to print usage to `stderr`, leave `stdout` empty, and exit `2`.
2. **Test Registration & F# DSL (`Suite`, `TestItem`, `suite`, `test`, `unitTest`, `group`, `beforeEach`, `afterEach`, `skip`, `todo`, `todoCheck`)**:
   - `type Harness = Suite`.
   - Test IDs must be non-empty and match `[A-Za-z0-9._/-]+`, with no duplicates.
   - `group prefix items` validates `prefix`, prepends `prefix + "/"` to nested test IDs, and composes `beforeEach` hooks outer-to-inner and `afterEach` hooks inner-to-outer inside a `try ... finally` block within panic containment.
   - `skip id reason` registers an entry that emits `ok <n> - <id> # SKIP <sanitized reason>` and records `Pass`.
   - `todo id reason` / `todoCheck id reason body` registers an entry that emits `# TODO <sanitized reason>` without failing the suite.
   - Invalid or duplicate IDs (or invalid group prefixes) are recorded as registration problems and emitted as `Bail out! <reason>` before any test runs, exiting `1`.
3. **TAP v14 Output & Upfront Flushed Plan**:
   - Emits `TAP version 14`, `# tf-lane: fsharp` (`Suite.Lane = "fsharp"`), `# tf-seed: <unsigned decimal>`.
   - Sorts IDs by unsigned UTF-8 byte order and shuffles with `Prng.shuffleOrder options.Seed ids`.
   - Writes `1..<N>\n` and **flushes** the output `TextWriter` before executing any test (so mid-run process exit leaves an incomplete stream detectable by `warrant_negctl.py`).
4. **Isolation & Panic Containment**:
   - Each test receives `Ctx(Prng.subSeed options.Seed id, options.Sabotage)`.
   - Any recoverable exception escaping a test body or hook (`not (ex :? OutOfMemoryException)`) is caught and converted to `Verdict.Fail("panic", "the test panicked")` without copying the exception message into TAP output (`VER00 §7.3`). `OutOfMemoryException` propagates unchecked.
   - Under `--sabotage always-pass`, `Ctx.DeepEqual` and `Ctx.ErrorIs` return `Verdict.Pass` while `Ctx.Seed`, panic containment, hand-constructed failures, and the failure-ID boundary check remain active.
5. **Serialization Boundary & YAML Escaping**:
   - Before printing `not ok <n> - <id>` for a `Fail` verdict, the runner checks `FailureId.isRegistered failureId`.
   - An unregistered or `null` failure ID immediately emits `Bail out! invalid failure id\n`, flushes, marks `RunSummary.Bailed = true`, retains prior `Passed`/`Failed` counts (without counting the malformed verdict), stops the suite, and exits `1`, never printing the offending ID or message.
   - `failure_id` and `message` are emitted as YAML double-quoted scalars via `CodingAdventures.TestBootstrap.L0.Suite.YamlQuote`.
   - Any `IOException` or `ObjectDisposedException` writing or flushing TAP output causes `L0Runner.runMain` to exit `1`.
   - `L0Runner.runMain` checks stdout usability (`Console.OpenStandardOutput() <> Stream.Null` when using default stdout) before running tests and exits `1` if stdout is closed/unwritable.

---

## 7. Level 1 Matchers (`expect`, `expectThrown`, `Expectation<'T>`, `Expect`, `BootstrapAssertionError`)

`BootstrapAssertionError` is type-aliased to `CodingAdventures.TestBootstrap.L0.AssertionFailedException`.

Both fluent method syntax (`expect(actual).toBe(expected)`, `expect(actual).not_.toBe(expected)`) and F# pipe syntax (`expect actual |> Expect.toBe expected`, `expect actual |> Expect.not_ |> Expect.toBe expected`) are supported, with terminal matchers returning `unit` so `<TreatWarningsAsErrors>true</TreatWarningsAsErrors>` never emits `FS0020`:
- `not_` / `Not` — negates the next assertion.
- `toBe` — identity / canonical IEEE-754 float/double bit equality (`-0.0 <> +0.0`, `NaN == NaN`).
- `toBeSameAs` — reference identity (`obj.ReferenceEquals`).
- `toEqual` — converts via `Tfv.fromObj` and compares with `Tfv.valuesEqual`.
- `toDeepEqual` — compares `Tfv.fromObj` against an explicit `TfvValue` via `Tfv.valuesEqual`.
- `toBeTrue`, `toBeFalse`, `toBeNull`, `toBeNotNull`, `toBeSome`, `toBeNone`, `toBeNaN`.
- `toBeGreaterThan`, `toBeGreaterThanOrEqual`, `toBeLessThan`, `toBeLessThanOrEqual`.
- `toBeCloseTo (expected: float, ?precision: int)` (default precision `2`, tolerance `10^-precision / 2`).
- `toContain (item: obj)` (`string` substring, `IDictionary` keys including F# `Map`, `IEnumerable` elements under `Tfv.valuesEqual`, `byte[]`).
- `toHaveLength (expected: int)` (`string`, `Array`, `ICollection`, `IEnumerable`).
- `toBeInstanceOf<'TTarget>()`.
- `expectThrown action` / `toThrow()`, `toThrowType<'TException>()`, `toThrowMessage(substring)` (raising `BootstrapAssertionError` with `FailureId = "no-error"` or `"wrong-error"`).

---

## 8. Self-Corpus, Negative Control, and Build Integration

- `SelfCorpus.buildSuite (records: TfvRecord seq) : Suite` turns every record in `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (85 cases) into a named test covering all 8 `op`s (`deep_equal`, `error_is`, `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`, `tfv_reject`) using only the F# L0/TFV surface.
- `cli/Program.fs` parses `RunOptions`, walks up from the working directory and application base to locate `code/specs/fixtures/test-bootstrap-v1/cases.tfv`, parses it via `Tfv.parseFile`, builds the suite via `SelfCorpus.buildSuite`, and runs `L0Runner.runMain`.
- `BUILD` and `BUILD_windows` declare `# needs-toolchain: python` and `# build-tool: deps=csharp/test-bootstrap`, and execute:
  1. `dotnet test tests/CodingAdventures.TestBootstrap.FSharp.Tests/CodingAdventures.TestBootstrap.FSharp.Tests.fsproj --disable-build-servers /p:CollectCoverage=true "/p:Include=[CodingAdventures.TestBootstrap.FSharp]*" /p:Threshold=95 /p:ThresholdType=line`
  2. `dotnet run --project cli/CodingAdventures.TestBootstrap.FSharp.Cli.fsproj --disable-build-servers`
  3. `python[3] ../../../scripts/warrant_negctl.py -- dotnet run --no-build --project cli/CodingAdventures.TestBootstrap.FSharp.Cli.fsproj --disable-build-servers -- --sabotage always-pass`
  4. `python[3] ../../../scripts/bootstrap_harness_conformance.py`
- `fsharp/test-bootstrap` is registered under `isTestBootstrapInput` / `testBootstrapPaths` in `code/programs/go/build-tool/repository_inputs.go` (alongside `csharp/test-bootstrap`, `kotlin/test-bootstrap`, etc.).
