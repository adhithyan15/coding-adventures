# TF01h — C# Bootstrap Harness (L0), TFV v1 AST, and Run Protocol

**Status:** Draft (spec-first; normative requirements, not implementation or test evidence).

**Parent:** [TF01 — The bootstrap harness (L0), TFV, and the run protocol](TF01-bootstrap-harness.md), [TF00](TF00-portable-test-framework.md), [VER00 §7.1–7.3](VER00-verified-shipping-program.md), [VER05g](VER05g-csharp-pbt-engine.md), [VER06h](VER06h-csharp-fuzz-engine.md). Plan: [polyglot-testing-tooling](VER-BACKLOG.d/polyglot-testing-tooling.md), item `PT-CS-L0`.

This specification defines the C# lane of the Level 0 bootstrap harness (`test-bootstrap`) and its Level 1 assertion helpers inside `code/packages/csharp/test-bootstrap` (`CodingAdventures.TestBootstrap`). It upgrades the existing C# package (which already houses the Level 2 `pbt-v1` and `fuzz-v1` engines, `Prng.SplitMix64`, `CorpusJson`, and `Tfv.TfvValidator`) to full TF01 Level 0 conformance while keeping **100% backward compatibility** with all existing exports used by C# callers and by `fsharp/test-bootstrap`.

---

## 1. Design Constraints and Placement

1. **Zero third-party runtime dependencies.** `CodingAdventures.TestBootstrap.csproj` targets `net9.0` and uses only the .NET Base Class Library and `System.Numerics.BigInteger`. `xunit` and `coverlet` remain test-project-only dependencies.
2. **Capability-free library.** The library performs no filesystem, process, environment, clock, or network access. `required_capabilities.json` remains `"capabilities": []`. Self-corpus evaluation accepts TFV text as a `string`; reading `code/specs/fixtures/test-bootstrap-v1/cases.tfv` from disk is isolated to tests and the standalone CLI project.
3. **Full backward compatibility.** Every existing public type and member in `CodingAdventures.TestBootstrap.Prng`, `Pbt`, `Fuzz`, `CorpusJson`, and `Tfv` (`TfvValidator`, `InvalidTfvException`) preserves its exact signature and behavior so `fsharp/test-bootstrap` and existing tests continue compiling and passing unchanged.
4. **Shared PRNG and FNV-1a.** TF01 §5.1–5.2 reuses `CodingAdventures.TestBootstrap.Prng.SplitMix64` (`NextU64`, `Bounded`, `Fnv1a64`, `SubSeed`) rather than introducing a duplicate PRNG implementation.
5. **Clean Coverlet boundary.** The standalone self-corpus CLI lives in `cli/CodingAdventures.TestBootstrap.Cli.csproj`. It is excluded from the library `.csproj` (`<Compile Remove="cli\**\*.cs" />`, etc.) and is not referenced by `CodingAdventures.TestBootstrap.Tests.csproj`, so Coverlet measures `CodingAdventures.TestBootstrap` directly against the 95% line-coverage threshold.

6. **Repository input selection follows evaluated SDK Compile items.** The C# consumer's Go repository-input selector must follow the shared `test-bootstrap` project Compile set. Under pinned Linux .NET SDK 10.0.404, the observed default `**/*.cs` glob includes `.cs`, `.cS`, `.Cs`, and `.CS`; compare these suffixes using ASCII case-insensitive rules. Apply ASCII-case-insensitive root-only `tests` and `cli` removals and SDK `bin` and `obj` exclusions. Hidden directories are excluded at any depth while hidden source filenames remain included; nested `tests`, `cli`, `bin`, and `obj` directories remain included. Treat this as a Linux SDK contract that requires actual SDK evaluation before implementation acceptance; it makes no native-Windows or non-ASCII case-folding claim.

---

## 2. Package Layout and Namespaces

```text
code/packages/csharp/test-bootstrap/
  ├── CodingAdventures.TestBootstrap.csproj   # Library (net9.0, zero external runtime deps)
  ├── Prng/SplitMix64.cs                      # Existing PRNG/FNV-1a/SubSeed + ShuffleOrder
  ├── Tfv/
  │   ├── TfvValidator.cs                     # Existing validator (preserved, delegates/shares strict parser)
  │   └── TfvCodec.cs                         # TFV v1 typed AST (TfvValue, TfvRecord), strict parser & canonical encoder
  ├── L0/
  │   ├── L0FailureIds.cs                     # Closed 15-ID failure vocabulary
  │   ├── Verdict.cs                          # Pure L0 Verdict (Pass, Fail, DeepEqual, ErrorIs)
  │   ├── Ctx.cs                              # Sabotage-aware test execution context
  │   ├── Runner.cs                           # Suite, RunOptions, Outcome, RunSummary, RunMain (TAP v14)
  │   ├── Assertions.cs                       # Level 1 Expect(...) / Expectation<T> helpers
  │   └── SelfCorpus.cs                       # Pure 85-case test-bootstrap-v1 corpus evaluator
  ├── cli/
  │   ├── CodingAdventures.TestBootstrap.Cli.csproj
  │   └── Program.cs                          # Standalone CLI replaying cases.tfv (--seed, --sabotage always-pass)
  └── tests/CodingAdventures.TestBootstrap.Tests/
      └── ...                                 # Unit, contract, corpus, negative-control, and L1 expectation tests
```

---

## 3. PRNG Extensions (`CodingAdventures.TestBootstrap.Prng`)

`SplitMix64` already provides:
- `NextU64()`, `Bounded(ulong n)`, `BoundedBig(BigInteger span)`
- `Fnv1a64(ReadOnlySpan<byte> data)`, `Fnv1a64(string s)`
- `SubSeed(ulong runSeed, string id)` computing `new SplitMix64(runSeed ^ Fnv1a64(id)).NextU64()`

TF01 §5.2 adds:
- `SplitMix64.ShuffleOrder(ulong runSeed, IEnumerable<string> ids)`:
  1. Validates `ids` is non-null (throws `ArgumentNullException` if null; throws `ArgumentException` if any element is null).
  2. Copies the IDs and sorts them by **UTF-8 byte order** (lexicographical unsigned byte comparison over `Encoding.UTF8.GetBytes`, matching Python `s.encode("utf-8")` and Rust `str::as_bytes()` even for non-ASCII scalars).
  3. Runs Fisher–Yates from `i = count - 1` down to `1`: draws `j = (int)rng.Bounded((ulong)(i + 1))` using `new SplitMix64(runSeed)` and swaps `items[i]` with `items[j]`.
  4. Returns the shuffled list without mutating the caller's collection.

---

## 4. TFV v1 Typed AST, Parser, and Canonical Encoder (`CodingAdventures.TestBootstrap.Tfv`)

### 4.1 AST Types

- `TfvKind`: `Null`, `Bool`, `Int`, `F64`, `Bytes`, `Text`, `List`, `Map`.
- `TfvValue`: immutable value node carrying:
  - `Kind` (`TfvKind`)
  - Canonical representation per variant:
    - `Null`: singleton `TfvValue.Null`
    - `Bool`: `TfvValue.True` / `TfvValue.False` (`TfvValue.FromBool(bool)`)
    - `Int`: `BigInteger` value + canonical decimal string (no leading zeros, never `"-0"`, at most `1000` decimal digits excluding `-`)
    - `F64`: raw IEEE-754 `ulong` bit pattern (`TfvValue.FromF64Bits(ulong)` and `TfvValue.FromDouble(double)` via `unchecked((ulong)BitConverter.DoubleToInt64Bits(value))`)
    - `Bytes`: defensive copy of `byte[]` (`TfvValue.FromBytes(ReadOnlySpan<byte>)`)
    - `Text`: validated strict UTF-8 `string` (lone surrogates rejected, `TfvValue.FromText(string)`)
    - `List`: immutable `IReadOnlyList<TfvValue>` (`TfvValue.FromList(IEnumerable<TfvValue>)`)
    - `Map`: immutable `IReadOnlyList<KeyValuePair<TfvValue, TfvValue>>` preserving written order, enforcing key uniqueness under `ValuesEqual` (`TfvValue.FromMap(...)`)
  - Accessors: `AsBool()`, `AsBigInteger()`, `AsIntText()`, `AsUInt64()`, `AsF64Bits()`, `AsDouble()`, `AsBytes()`, `AsText()`, `AsList()`, `AsMap()`.
  - Methods: `Encode()` (canonical TFV token notation), `DeepEquals(TfvValue? other)`.
- `TfvRecord`: `Id` (`string`), `Fields` (`IReadOnlyList<KeyValuePair<string, TfvValue>>`), `Field(string name)` (`TfvValue?`).

### 4.2 Strict Parser (`TfvCodec.ParseFile`)

Enforces every TF01 §2 and §8.1 rule, throwing `InvalidTfvException` (preserving `"invalid TFV: line N: ..."` and 64-char token clipping):
- Rejects `null`, empty files, leading UTF-8 BOM (`U+FEFF`), and any first line not equal to `"tfv 1"`.
- Accepts an optional single trailing `\n`; rejects `\r` in header or any record line (blank and `#` comment lines are skipped whole after the header, while line numbers still count them).
- Rejects leading, trailing, or doubled spaces, tabs, and non-ASCII spaces (single ASCII `' '` only).
- Record IDs match `[A-Za-z0-9._/-]+`; duplicate record IDs anywhere in the file are rejected in $O(1)$ amortized time via a `HashSet<string>`.
- Field names match `[a-z][a-z0-9_]*`; duplicate field names within a record are rejected.
- `R<n>`, `L<n>`, `M<n>` counts must be `"0"` or `[1-9][0-9]*` fitting `int` (`<= 9` digits). Collections are built incrementally with **zero capacity pre-allocation** from the parsed count.
- `I<int>`: optional `-`, `"0"` or `[1-9][0-9]*`, never `I-0`, at most `1000` digits (sign excluded).
- `D<16 hex>`: exact 16 lowercase hex digits `[0-9a-f]`.
- `X<hex>`, `S<hex>`: even-length lowercase hex; `S` must decode as strict UTF-8 (`new UTF8Encoding(false, true)`).
- Container nesting: outermost container is depth `1`; depth `64` is accepted, depth `65` is rejected.
- Map keys: duplicate keys under `TfvCodec.ValuesEqual` are rejected (e.g., two different NaN bit patterns are duplicates; `+0.0` and `-0.0` are distinct).
- `TfvValidator.Validate(string text)` preserves its `MaxInput` (`1 MiB`) cap and delegates parsing/validation to `TfvCodec.ParseFile(text)`.

### 4.3 Deep Equality & Canonical Encoding (`TfvCodec`)

- `CanonicalF64Bits(ulong bits)`: if `(bits >> 52 & 0x7ff) == 0x7ff` and `(bits & 0x000f_ffff_ffff_ffffUL) != 0`, returns `0x7ff8_0000_0000_0000UL`; otherwise returns `bits` unchanged (`-0.0` `0x8000_0000_0000_0000UL` remains unequal to `+0.0` `0UL`, and `+inf`/`-inf` remain distinct from NaN).
- `ValuesEqual(TfvValue a, TfvValue b)`: exact TF01 §3.1 equivalence relation across all 8 kinds. Map equality ignores entry order and matches each key to a unique `ValuesEqual` key in the other map with a `ValuesEqual` value.
- `Encode(TfvValue value)` / `EncodeFile(IEnumerable<TfvRecord> records)`: canonical prefix notation (`N`, `T`, `F`, `I<int>`, `D<16 hex>`, `X<hex>`, `S<hex>`, `L<n> ...`, `M<n> ...`), byte-identical to accepted canonical TFV lines.

---

## 5. L0 Harness, Closed Vocabulary, and TAP v14 Protocol (`CodingAdventures.TestBootstrap.L0`)

### 5.1 Closed 15-ID Failure Vocabulary (`L0FailureIds`)

`L0FailureIds.RegisteredFailureIds` contains exactly the 15 TF01/VER05/VER06 protocol IDs:
1. `not-deep-equal`
2. `no-error`
3. `wrong-error`
4. `panic`
5. `corpus-mismatch`
6. `corpus-malformed`
7. `property-counterexample`
8. `property-exhausted`
9. `property-timeout`
10. `property-panic`
11. `fuzz-crash`
12. `fuzz-timeout`
13. `fuzz-oom`
14. `fuzz-leak`
15. `fuzz-panic`

`L0FailureIds.IsRegisteredFailureId(string? id)` returns `true` iff `id` is an exact ordinal match for one of the 15 IDs.

### 5.2 Verdict Core (`Verdict` and `Ctx`)

- `Verdict`: immutable result (`IsPass`, `IsFail`, `FailureId`, `Message`) with `Verdict.Pass`, `Verdict.Fail(string failureId, string message)`, `Verdict.DeepEqual(TfvValue actual, TfvValue expected)`, and `Verdict.ErrorIs(string? raised, string expectedId)`.
  - `DeepEqual` returns `Pass` when `ValuesEqual(actual, expected)` holds, else `Fail("not-deep-equal", $"expected {expected.Encode()}, got {actual.Encode()}")`.
  - `ErrorIs(null, expectedId)` returns `Fail("no-error", ...)`; `ErrorIs(id, expectedId)` returns `Pass` when `string.Equals(id, expectedId, StringComparison.Ordinal)`, else `Fail("wrong-error", ...)`.
- `Ctx`: exposes `ulong Seed`, `Verdict DeepEqual(TfvValue actual, TfvValue expected)`, and `Verdict ErrorIs(string? raised, string expectedId)`. When sabotage mode (`--sabotage always-pass`) is active, `Ctx.DeepEqual` and `Ctx.ErrorIs` return `Verdict.Pass`, while `Ctx.Seed` is unchanged.

### 5.3 Runner, TAP v14 Output, and Bail-Out (`Suite`, `RunOptions`, `RunMain`)

- `RunOptions`: `Seed` (`ulong`, default `0`), `Sabotage` (`bool`, default `false`).
  - `ParseArgs(IEnumerable<string> args)` accepts `--seed <ascii u64>` (digits `0-9` only, leading zeros accepted, repeated `--seed` takes the last), `--sabotage always-pass`, and `--nocapture` (ignored). Everything else fails and causes `RunMain` to exit `2` (`RunOptions.UsageExit`) without touching stdout.
- `Suite`:
  - `Add(string id, Func<Ctx, Verdict> body)`: records registration problems if `id` is empty, contains characters outside `[A-Za-z0-9._/-]`, or duplicates an already-registered ID.
  - `Run(RunOptions options, TextWriter output, TextWriter? errorOutput = null)` and `RunRecorded(...)`:
    1. Emits LF-terminated header:
       ```tap
       TAP version 14
       # tf-lane: csharp
       # tf-seed: <seed>
       ```
    2. If any registration problems exist, emits `Bail out! <escaped problems>` and returns `Bailed = true` (exit code `1`) before any test runs.
    3. Sorts and shuffles IDs via `SplitMix64.ShuffleOrder(options.Seed, ids)`.
    4. Writes `1..<N>\n` and **flushes `output` immediately** before running the first test.
    5. Executes each test with `Ctx(SplitMix64.SubSeed(options.Seed, id), options.Sabotage)` inside `try { ... } catch (Exception ex) when (Safe.Recoverable(ex))`. Any escaping recoverable exception becomes `Verdict.Fail("panic", "the test panicked")` without copying `ex.Message` or user inputs into TAP (`OutOfMemoryException` propagates per `Safe.Recoverable`).
    6. At the TAP serialization boundary, checks `L0FailureIds.IsRegisteredFailureId(verdict.FailureId)` before printing `not ok` or incrementing counts. On an unregistered ID, emits `Bail out! invalid failure id\n`, flushes, marks `Bailed = true`, stops immediately without counting the malformed verdict or printing the offending ID/message, and exits `1`.
    7. Escapes `failure_id` and `message` as YAML double-quoted scalars (`\"`, `\\`, `\n`, `\r`, `\t`, and `\uXXXX` for control characters, `U+2028`, `U+2029`, `U+FEFF`).
- `RunMain.Run(Suite suite, string[] args, TextWriter? stdout = null, TextWriter? stderr = null)`:
  - Checks stdout usability (`Console.OpenStandardOutput() != Stream.Null` when using default stdout) and catches `IOException` / `ObjectDisposedException` on writes/flushes so closed or unwritable stdout returns exit code `1`.
  - Returns `0` iff `!summary.Bailed && summary.Failed == 0`, `1` on failure/bail-out/stdout error, `2` on invalid CLI arguments.

---

## 6. Level 1 Expectation Helpers (`Assertions.Expect(...)`)

`CodingAdventures.TestBootstrap.L0` provides Level 1 assertions in `Assertions` and `Expectation<T>` (raising `AssertionFailedException` on mismatch):
- `Assertions.Expect<T>(T actual)` and `Assertions.Expect(Action action)` (plus `using static CodingAdventures.TestBootstrap.L0.Assertions;` ergonomics).
- `.Not`: negates the next matcher.
- `.ToBe(T expected)`: exact identity (reference/value equality, `-0.0 != +0.0`, `NaN == NaN` via `BitConverter.DoubleToInt64Bits` / `SingleToInt32Bits`).
- `.ToEqual(object? expected)` / `.ToDeepEqual(TfvValue expected)`: converts primitives, `BigInteger`, `byte[]`, sequences, dictionaries, and `TfvValue` into `TfvValue` and evaluates `TfvCodec.ValuesEqual`.
- `.ToBeTrue()`, `.ToBeFalse()`, `.ToBeNull()`, `.ToNotBeNull()`, `.ToBeNaN()`, `.ToBeInstanceOf<TTarget>()`.
- `.ToBeGreaterThan`, `.ToBeGreaterThanOrEqual`, `.ToBeLessThan`, `.ToBeLessThanOrEqual`, `.ToBeCloseTo(double expected, int precision = 2)`.
- `.ToContain(object? item)`, `.ToHaveLength(int length)`.
- `.ToThrow()`, `.ToThrow<TException>()`, `.ToThrow(string expectedSubstring)`.

---

## 7. Self-Corpus Evaluator (`SelfCorpus`) and Standalone CLI (`cli/`)

- `SelfCorpus.BuildSuite(string tfvText)` parses the `test-bootstrap-v1` TFV document (`85` cases) and registers one test per record, dispatching all 8 ops (`deep_equal`, `error_is`, `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`, `tfv_reject`). Missing or mis-kinded fields return `Verdict.Fail("corpus-malformed", ...)`; mismatches against expected corpus answers return `Verdict.Fail("corpus-mismatch", ...)`.
- `cli/Program.cs` locates `code/specs/fixtures/test-bootstrap-v1/cases.tfv` by walking up from `Directory.GetCurrentDirectory()` and `AppContext.BaseDirectory`, builds the suite with `SelfCorpus.BuildSuite`, and runs `RunMain.Run(suite, args)`.

---

## 8. Verification and Negative Controls

1. `dotnet test` with Coverlet scoped to `[CodingAdventures.TestBootstrap]*` and `Threshold=95` (line coverage).
2. Standalone CLI run (`dotnet run --project cli/CodingAdventures.TestBootstrap.Cli.csproj --disable-build-servers`) passing all 85 cases (`exit 0`, `1..85`, all `ok`).
3. Negative control via `warrant_negctl.py -- dotnet run --no-build --project cli/CodingAdventures.TestBootstrap.Cli.csproj --disable-build-servers -- --sabotage always-pass` verifying non-zero exit, single `1..85` plan, ordered points, no `Bail out!`, and `not ok` on every `deep_equal`/`error_is` expected-fail case.
4. `bootstrap_harness_conformance.py` verifying `cases.json` / `cases.tfv` agreement.
5. `csharp/test-bootstrap` registered under `isTestBootstrapInput` / `testBootstrapPaths` in `code/programs/go/build-tool/repository_inputs.go`.
