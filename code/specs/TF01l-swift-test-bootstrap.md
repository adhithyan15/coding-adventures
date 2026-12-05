# TF01l — Swift Bootstrap Harness (L0) & Zero-Dependency Test Runner

**Status:** Specification (specs-first delivery under TF00, TF01, and VER00 §7.1).

**Parent:**
- [TF00 — Portable Test Framework](TF00-portable-test-framework.md)
- [TF01 — The Bootstrap Harness (L0), TFV, and the Run Protocol](TF01-bootstrap-harness.md)
- [VER00 — Verified Shipping Program](VER00-verified-shipping-program.md) (§2.1, §5, §7.1, §7.3)
- [VER05k — Swift Property-Based Testing Engine](VER05k-swift-pbt-engine.md)
- [VER06l — Swift Coverage-Guided Fuzz Engine](VER06l-swift-fuzz-engine.md)
- [TF01a — TypeScript Bootstrap Harness (L0)](TF01a-typescript-test-bootstrap.md)
- [TF01e — Dart Bootstrap Harness (L0)](TF01e-dart-test-bootstrap.md)
- [TF01f — Java Bootstrap Harness (L0)](TF01f-java-test-bootstrap.md)
- `code/specs/fixtures/test-bootstrap-v1/` (`cases.json`, `cases.tfv`)

---

## 1. Motivation and Boundary

`code/packages/swift/test-bootstrap` (`TestBootstrap`) already hosts the Swift lane's deterministic PRNG (`SplitMix64`, `fnv1a64`, `subSeed`), Level 2 property-based testing engine (`Runner`, `Gens`, `Shrink`, `ShrinkBudget`, VER05k), Level 2 coverage-guided fuzz engine (`FuzzEngine`, `Mutate`, `Bitmap`, `Handle`, VER06l), strict JSON helpers (`StrictJson`), and a TFV v1 validator (`Tfv.validate`, `Tfv.isValid`). Previously, it lacked the **Level 0 bootstrap harness** of TF01: typed TFV v1 AST parsing and canonical encoding, canonical IEEE-754 float64 bit equality, `shuffleOrder`, the closed 15-ID failure vocabulary, the `Harness` (`Suite`/`Ctx`/`runMain`) TAP v14 run protocol, Level 1 `expect(...)` matchers, and the 85-case `test-bootstrap-v1` self-corpus evaluator and standalone executable `self-corpus-runner` with `--sabotage always-pass`.

This specification completes TF01 Level 0 conformance in `code/packages/swift/test-bootstrap` under these invariants:

1. **Zero External Package Dependencies:** The package uses only the Swift standard library and `Foundation` (no third-party SwiftPM dependencies).
2. **100% Backward Compatibility:** All existing PBT (`VER05k`) and Fuzz (`VER06l`) public APIs (`SplitMix64`, `BigInt`, `Runner`, `Options`, `FailureIds`, `Verdict`, `FuzzEngine`, `FuzzFailureIds`, `Outcome`, `Tfv.validate`, `Tfv.isValid`, `TfvError`, etc.) and tests remain intact and passing. New L0 symbols avoid colliding with PBT's `Options`/`FailureIds`/`Verdict`/`Runner` or Fuzz's `Outcome` by placing the L0 run-protocol surface under `Harness` (with non-colliding top-level convenience aliases `Ctx`, `Suite`, `L0Verdict`, `BootstrapFailureIds`, `RunOptions`, `RunOutcome`, `RunSummary`, `runMain`, `isRegisteredFailureId`, and `expect`).
3. **Swift 6 Strict-Concurrency Clean:** All new library sources, executable sources, and test suites compile warning-free on Swift 6 across macOS, Linux, and Windows, with `Sendable` conformance on all new public value/error/context/verdict types and `@Sendable` closures.
4. **Pure Library Core:** The TFV parser/encoder, verdict core, PRNG, `Harness` (`Suite`/`Ctx`), `Expectation`, and `SelfCorpus` evaluator perform no filesystem, network, process, or clock I/O. Only the standalone executable target `self-corpus-runner` locates and reads `code/specs/fixtures/test-bootstrap-v1/cases.tfv` from the repository checkout. `required_capabilities.json` retains `"capabilities": []`.
5. **Sabotage Proof via `warrant_negctl.py`:** Standalone `self-corpus-runner` replays all 85 cases in `cases.tfv`, flushes the `1..N` TAP plan before running any test, and supports `--sabotage always-pass` verified externally by `code/scripts/warrant_negctl.py`.

---

## 2. Package Architecture

Package root: `code/packages/swift/test-bootstrap`  
SwiftPM package & library name: `TestBootstrap`  
Standalone CLI executable product/target: `self-corpus-runner`

```text
code/packages/swift/test-bootstrap/
  ├── Package.swift                  # Zero external deps; library TestBootstrap + executableTarget self-corpus-runner + testTarget TestBootstrapTests
  ├── .gitignore                     # .build/, .swiftpm/, Package.resolved, *.xcodeproj/
  ├── BUILD                          # # needs-toolchain: python; xcrun swift / swift test, build, self-corpus-runner, warrant_negctl.py
  ├── BUILD_windows                  # # needs-toolchain: python; Windows parity recipe
  ├── README.md
  ├── CHANGELOG.d/
  ├── required_capabilities.json     # capabilities: []
  ├── Sources/
  │   ├── TestBootstrap/
  │   │   ├── Tfv.swift              # Existing validator + TfvValue AST, TfvRecord, parseFile, encode*, canonicalF64, Double bit ops, valuesEqual, toValue
  │   │   ├── SplitMix64.swift       # Existing SplitMix64, fnv1a64, subSeed + boundedStrict, shuffleOrder
  │   │   ├── L0/
  │   │   │   ├── BootstrapFailureIds.swift  # Closed 6-ID L0 + 4-ID PBT + 5-ID Fuzz = 15-ID vocabulary & isRegisteredFailureId
  │   │   │   ├── Harness.swift      # lane = "swift", Verdict, Ctx, Suite, Options, Outcome, Summary, parseArgs, yamlQuote, deepEqual, errorIs, runMain
  │   │   │   ├── Matchers.swift     # Level 1 expect(...) -> Expectation<T> & BootstrapAssertionError
  │   │   │   └── SelfCorpus.swift   # Pure 85-case test-bootstrap-v1 evaluator & buildSuite
  │   │   ├── Fuzz/                  # Existing VER06l engine (unchanged)
  │   │   └── ...                    # Existing VER05k PBT engine (unchanged)
  │   └── SelfCorpusRunner/
  │       └── main.swift             # Standalone CLI target `self-corpus-runner` replaying test-bootstrap-v1/cases.tfv
  └── Tests/
      └── TestBootstrapTests/
          ├── TfvAstTests.swift      # TFV AST parser/encoder round-trip, rejection vectors, f64 bit ops, valuesEqual, toValue
          ├── L0ContractsTests.swift # 15-ID vocabulary, shuffleOrder, TAP v14, panic containment, YAML escaping, CLI args, bail-outs, output error propagation
          ├── MatchersTests.swift    # Level 1 expect(...) matchers & .not negation
          ├── SelfCorpusTests.swift  # Full 85-case test-bootstrap-v1 replay + --sabotage always-pass set-equality check
          └── ...                    # Existing PBT & Fuzz tests (unchanged)
```

---

## 3. TFV v1 Typed AST, Parser, and Canonical Encoder

`Tfv.swift` extends the existing `Tfv` namespace and `TfvError` (`Error, Equatable, Sendable`, preserving `message` starting with `"invalid TFV: "` and adding `public let line: Int?`):

1. **Typed AST (`TfvValue: Sendable` and `TfvRecord: Sendable`):**
   - `TfvValue.null` (`N`)
   - `TfvValue.bool(Bool)` (`T` / `F`)
   - `TfvValue.int(String)` (`I<int>`): canonical decimal text matching `^-?(0|[1-9][0-9]*)$`, rejecting `I-0`, leading zeros (`I007`), non-ASCII digits, and digit counts exceeding `1000` (sign excluded). Factory `TfvValue.intValue(_ text: String) throws -> TfvValue` validates canonical syntax; `TfvValue.fromUInt64(_:)`, `TfvValue.fromInt(_:)`, and `TfvValue.fromBigInt(_:)` construct `.int` cleanly. Accessors: `asUInt64`, `asInt`, `asText`, `asBytes`, `asList`, `asMap`.
   - `TfvValue.f64(UInt64)` (`D<16 hex>`): raw unsigned 64-bit IEEE-754 bit pattern. `TfvValue.fromDouble(_ value: Double)` wraps `value.bitPattern`, preserving `-0.0` (`0x8000_0000_0000_0000`) and distinct NaN payloads.
   - `TfvValue.bytes([UInt8])` (`X<hex>`)
   - `TfvValue.text(String)` (`S<hex>`)
   - `TfvValue.list([TfvValue])` (`L<n> v1 ... vn`)
   - `TfvValue.map([(TfvValue, TfvValue)])` (`M<n> k1 v1 ... kn vn`) where no two keys are `Tfv.valuesEqual`.
   - `TfvRecord`: `id: String`, `fields: [(String, TfvValue)]`, and `func field(_ name: String) -> TfvValue?`.
   - Note: `TfvValue` intentionally omits synthesized `Equatable` so callers always compare via `Tfv.valuesEqual` (handling NaN equivalence, `-0.0 != +0.0`, byte-exact UTF-8 text comparison, and order-insensitive maps).
2. **Strict Parser (`Tfv.parseFile(_ text: String) throws -> [TfvRecord]`):**
   - Enforces `maxInput` (`1 << 20` bytes), strict UTF-8 (`StrictJson.isValidUTF8`), and line splitting on `0x0A` (`\n`, stripping at most one trailing empty element).
   - Line 1 must be literally `tfv 1` (rejects empty input, single `\n`, leading BOM `U+FEFF`, and `tfv 1\r`).
   - Blank lines and `#` comment lines after line 1 are skipped (1-based line numbers preserved); `\r` anywhere in a record line is rejected.
   - Tokens are separated by single ASCII spaces (`0x20`); leading, trailing, or doubled spaces produce empty tokens and are rejected.
   - Record IDs match `^[A-Za-z0-9._/-]+$` (ASCII only) and must be unique across the file (tracked with `Set<String>` in linear time).
   - Field counts `R<n>`, `L<n>`, `M<n>` require canonical non-negative integer syntax `^(0|[1-9][0-9]*)$` bounded without pre-allocating memory from untrusted counts.
   - Field names `K<name>` match `^[a-z][a-z0-9_]*$`, preserve order, and must not repeat within a record.
   - `S<hex>` validates strict RFC 3629 UTF-8 (`StrictJson.isValidUTF8`).
   - Container nesting depth: outermost container is depth `1`; depth `64` is accepted and depth `65` throws `TfvError`.
   - Map keys: rejects duplicate keys under `Tfv.valuesEqual` (e.g., two NaNs with different bit payloads).
   - `Tfv.validate(_ text: String)` delegates directly to `Tfv.parseFile(text)`, keeping `Tfv.isValid(_:)` and all existing `JsonTfvTests` assertions intact.
3. **Canonical Encoder (`Tfv.encodeValue`, `Tfv.encodeRecord`, `Tfv.encodeFile`):**
   - Serializes AST values back into canonical TFV tokens (`N`, `T`, `F`, `I<int>`, `D<16 lowercase hex>`, `X<lowercase hex>`, `S<lowercase utf8 hex>`, `L<n> ...`, `M<n> ...`) such that re-encoding parsed records reproduces every input record line byte-for-byte.

---

## 4. Bit-Exact Deep Equality & IEEE-754 Float64 Bit Operations

### 4.1 IEEE-754 Float64 Bit Operations

All float64 bit conversions use Swift's native `Double.bitPattern` and `Double(bitPattern:)` with explicit big-endian byte layout:
- `Tfv.doubleToF64Bits(_ value: Double) -> UInt64`: returns `value.bitPattern`.
- `Tfv.f64BitsToDouble(_ bits: UInt64) -> Double`: returns `Double(bitPattern: bits)`.
- `Tfv.f64BitsToBigEndianBytes(_ bits: UInt64) -> [UInt8]`: emits the 8 bytes from MSB (`bits >> 56`) down to LSB (`bits & 0xff`).
- `Tfv.bigEndianBytesToF64Bits(_ bytes: [UInt8]) -> UInt64?`: requires `bytes.count == 8` and reconstructs the `UInt64` in big-endian order.
- `Tfv.canonicalF64(_ bits: UInt64) -> UInt64`: if `(bits & 0x7ff0_0000_0000_0000) == 0x7ff0_0000_0000_0000 && (bits & 0x000f_ffff_ffff_ffff) != 0`, returns `0x7ff8_0000_0000_0000` (canonical quiet NaN); otherwise returns `bits` unchanged, keeping `-0.0` (`0x8000_0000_0000_0000`) distinct from `+0.0` (`0x0000_0000_0000_0000`).
- `Tfv.f64Equals(_ a: Double, _ b: Double) -> Bool`: compares `canonicalF64(a.bitPattern) == canonicalF64(b.bitPattern)`.

### 4.2 `valuesEqual`, `deepEqual`, `errorIs`, and `toValue`

- `Tfv.valuesEqual(_ a: TfvValue, _ b: TfvValue) -> Bool`:
  - Different cases never compare equal (`.int("1")` != `.f64(0x3ff0_0000_0000_0000)`, `.bytes([0x61])` != `.text("a")`).
  - `.null`: always `true`.
  - `.bool`: boolean equality.
  - `.int`: canonical decimal integer equality (`a == b`, or mathematical integer equality if canonicalized).
  - `.f64`: `canonicalF64(a) == canonicalF64(b)`.
  - `.bytes`: byte-array equality (`a == b`).
  - `.text`: **exact UTF-8 byte sequence equality** (`a.utf8.elementsEqual(b.utf8)`), never Swift's Unicode canonical equivalence `==` (so `"\u{e9}"` != `"e\u{301}"`).
  - `.list`: same length and pairwise `valuesEqual`.
  - `.map`: same entry count and bijective `valuesEqual` match on `(key, value)` pairs regardless of entry order.
- `Harness.deepEqual(_ actual: TfvValue, _ expected: TfvValue) -> Harness.Verdict`:
  - Returns `.pass` if `Tfv.valuesEqual(actual, expected)`, else `.fail(failureId: "not-deep-equal", message: "expected \(Tfv.encodeValue(expected)), got \(Tfv.encodeValue(actual))")`.
- `Harness.errorIs(_ raised: String?, _ expectedId: String) -> Harness.Verdict`:
  - `raised == nil`: `.fail(failureId: "no-error", message: "expected error \(debugQuoted(expectedId)), none raised")`
  - `raised == expectedId` (byte-exact `utf8.elementsEqual`): `.pass`
  - Otherwise: `.fail(failureId: "wrong-error", message: "expected error \(debugQuoted(expectedId)), got \(debugQuoted(raised!))")`
- `Tfv.toValue(_ value: Any?) throws -> TfvValue`:
  - Converts Swift values (`nil`, `Bool`, signed/unsigned fixed-width integers, `BigInt`, `Double`, `Float`, `[UInt8]`, `Data`, `String`, arrays/sequences, dictionaries, and `TfvValue`) to `TfvValue`. `[UInt8]` and `Data` are checked before generic arrays/sequences so byte arrays map to `.bytes`, not `.list`.

---

## 5. Deterministic PRNG, Shuffle, and Sub-Seeds

`SplitMix64.swift` already provides `SplitMix64`, `fnv1a64`, and `subSeed` (which computes `SplitMix64(seed: runSeed ^ fnv1a64(id)).nextU64()`, matching TF01 §5.2 rule 4). TF01l adds:
- `SplitMix64.boundedStrict(_ n: UInt64) throws -> UInt64`: enforces TF01 §8.5 (`1 <= n <= 2^32`, throwing `PbtError.invalidArgument` outside `[1, 1 << 32]`) and delegates to `bounded(n)`.
- `shuffleOrder(_ seed: UInt64, _ ids: [String]) -> [String]`:
  1. Copies `ids` and sorts by **unsigned UTF-8 byte order** (`$0.utf8.lexicographicallyPrecedes($1.utf8)`), never Swift's `String.<`.
  2. Runs Fisher–Yates from `i = order.count - 1` down to `1` with `SplitMix64(seed: seed)`, swapping `order[i]` with `order[Int(try! rng.boundedStrict(UInt64(i + 1)))]`.

---

## 6. Closed 15-ID Failure Vocabulary

`BootstrapFailureIds` (and top-level `isRegisteredFailureId(_ id: String?) -> Bool`) defines the complete TF01 §5.3 closed vocabulary:

| Layer | Registered IDs |
|---|---|
| L0 Core & Runner (`l0All`) | `not-deep-equal`, `no-error`, `wrong-error`, `panic`, `corpus-mismatch`, `corpus-malformed` |
| L2 Property (`FailureIds.all`) | `property-counterexample`, `property-exhausted`, `property-timeout`, `property-panic` |
| L3 Fuzz (`FuzzFailureIds.all`) | `fuzz-crash`, `fuzz-timeout`, `fuzz-oom`, `fuzz-leak`, `fuzz-panic` |

`isRegisteredFailureId` compares byte-for-byte (`utf8.elementsEqual`) so trailing whitespace, uppercase, or Unicode confusables are rejected. `Suite.runRecorded` enforces `isRegisteredFailureId` at the TAP serialization boundary before emitting any `not ok` line or YAML diagnostic block, guarding even directly constructed `Harness.Verdict.fail(failureId:message:)` values. An unregistered ID emits `Bail out! invalid failure id`, retains prior `passed`/`failed` counts without counting the malformed verdict, halts execution without printing the offending ID or message, and exits `1`.

---

## 7. Run Protocol, TAP v14, and Sabotage Mode (`Harness`)

`Harness.lane == "swift"` and `Harness.usageExit == 2`.

1. **CLI Arguments (`Harness.parseArgs(_ args: [String]) throws -> Harness.Options`):**
   - `--seed <decimal u64>`: ASCII digits `[0-9]+` only, fitting unsigned `UInt64` `[0, 2^64 - 1]`. Repeated `--seed` keeps the last value; leading zeros (`007`) are accepted.
   - `--sabotage always-pass`: enables sabotage mode; any other value or missing value throws `Harness.UsageError`.
   - `--nocapture`: accepted and ignored.
   - Any unknown flag or positional argument throws `Harness.UsageError`, causing `Harness.runMain` (`runMain`) to write diagnostics to `stderr`, write nothing to `stdout`, and return exit code `2`.
2. **Test Registration (`Suite.add(_ id: String, _ body: @escaping @Sendable (Ctx) throws -> Verdict)`):**
   - Records invalid IDs (empty or containing any byte outside `[A-Za-z0-9._/-]`) and duplicate IDs as registration problems.
   - When `Suite.runRecorded` runs, any registration problem emits `TAP version 14`, `# tf-lane: swift`, `# tf-seed: <seed>`, and `Bail out! <reason>` before emitting a plan or running any test, returning `Summary(..., bailed: true)` with `exitCode == 1`.
3. **Plan-First Streaming & Thrown-Error Containment:**
   - Sorts IDs by UTF-8 byte order and shuffles with `shuffleOrder(options.seed, ids)`.
   - Writes `1..<N>` and **flushes** the output sink before executing any test.
   - Executes each test with `Ctx(seed: subSeed(options.seed, id), sabotage: options.sabotage)` inside `do { verdict = try body(ctx) } catch { verdict = .fail(failureId: "panic", message: "the test panicked") }`, never copying thrown error text into TAP.
   - YAML diagnostic values (`failure_id`, `message`) are formatted with `Harness.yamlQuote`, escaping `"`, `\`, `\n`, `\t`, `\r`, C0/DEL/C1 controls (`U+0000..U+001F`, `U+007F..U+009F`), `U+2028`, `U+2029`, and `U+FEFF` as `\uXXXX`.
   - Output sink write/flush errors throw out of `Suite.runRecorded` and cause `Harness.runMain` to return exit code `1`.
4. **Exit Statuses:**
   - `0`: every test passed, no bail-out, and output flushed cleanly.
   - `1`: at least one test failed, a `Bail out!` occurred, or writing/flushing output failed.
   - `2`: invalid CLI arguments (`stdout` stays empty).
5. **Sabotage Mode (`--sabotage always-pass`):**
   - Overrides only `Ctx.deepEqual` and `Ctx.errorIs` to return `.pass`. Over `test-bootstrap-v1/cases.tfv`, every `deep_equal`/`error_is` record whose expected verdict is `"fail"` fails with `corpus-mismatch`, while all other cases remain `ok`, satisfying all five rules of `code/scripts/warrant_negctl.py`.

---

## 8. Level 1 Matchers API (`expect(...)`)

`expect<T>(_ actual: T) -> Expectation<T>` provides fluent Level 1 assertions with `.not` inversion, throwing `BootstrapAssertionError` (`Error, Equatable, Sendable, CustomStringConvertible`) on failure:
- `.toBe(_ expected: Any?)`: `Double`/`Float` compared via `Tfv.f64Equals` (`-0.0 != +0.0`, `NaN == NaN`); `String` via UTF-8 byte equality; `BigInt`, `Bool`, integers, and `nil` by value; reference types by identity `===`.
- `.toEqual(_ expected: Any?)`: TF01 structural and bit-exact deep equality via `Tfv.toValue` + `Tfv.valuesEqual`.
- `.toStrictEqual(_ expected: Any?)`: `valuesEqual` plus Swift runtime type compatibility (`type(of: actual) == type(of: expected)` recursively across containers).
- `.toBeTruthy()`, `.toBeFalsy()`, `.toBeTrue()`, `.toBeFalse()`.
- `.toBeNull()`, `.toBeNotNull()`.
- `.toBeNaN()`.
- `.toBeGreaterThan(_:)`, `.toBeGreaterThanOrEqual(_:)`, `.toBeLessThan(_:)`, `.toBeLessThanOrEqual(_:)` (over `Comparable` / numeric / `BigInt` values, rejecting NaN comparisons).
- `.toBeCloseTo(_ expected: Double, precision: Int = 2)` (`abs(actual - expected) < pow(10.0, -Double(precision)) / 2.0`).
- `.toContain(_ item: Any?)` (`String` substring, `[UInt8]`/`Data` byte, `Sequence` element via `Tfv.valuesEqual`, `Dictionary` key via `Tfv.valuesEqual`).
- `.toHaveLength(_ expectedLength: Int)` (`String`, `Collection`, `Data`).
- `.toBeInstanceOf<E>(_ type: E.Type)` (`actual is E`).
- `.toThrow()` / `.toThrow(substring:)` / `.toThrow(errorType:)` (for throwing closures `() throws -> Any?` or `() throws -> Void`).

---

## 9. Conformance, Verification, and Build-Tool Integration

1. **Unit & Contract Suites (`swift test`):**
   - Full TFV AST/parser/encoder conformance and rejection suite (every rejection vector from TF01 §8.1 including BOM, CRLF, CR in comments vs records, strict UTF-8 overlongs/surrogates/out-of-range, 1000 vs 1001 digits, depth 64 vs 65, duplicate NaN map keys).
   - Pure verdict core, IEEE-754 float64 bit ops (`Double.bitPattern`/`Double(bitPattern:)`), `valuesEqual`, `toValue`, and 15-ID vocabulary checks.
   - `Harness` (`Suite`/`Ctx`/`runMain`) contracts: CLI argument validation, deterministic UTF-8 byte-order sorting and shuffling, sub-seed isolation, `do/catch` panic containment without leaking error messages, YAML line-safety across `U+0000..U+2FFF`, invalid/duplicate test ID bail-out, invalid failure ID bail-out at serialization boundary, and output-sink error propagation.
   - Full Level 1 `expect(...)` matcher & `.not` test suite.
   - Full 85-case `SelfCorpus` replay + `--sabotage always-pass` set-equality verification.
2. **Standalone `self-corpus-runner` & Sabotage Control (`BUILD` / `BUILD_windows`):**
   - Both `BUILD` and `BUILD_windows` declare `# needs-toolchain: python` on line 1.
   - Both preserve the package's platform-aware `swift` invocation pattern (`xcrun swift` on macOS, `swift` on Linux, `@where swift` guard on Windows), running:
     1. `swift test --enable-code-coverage --verbose`
     2. `swift build --product self-corpus-runner`
     3. `swift run --skip-build self-corpus-runner`
     4. `python[3] ../../../scripts/warrant_negctl.py -- [xcrun] swift run --skip-build self-corpus-runner --sabotage always-pass`
3. **Build-Tool Registration:**
   - Registered in `code/programs/go/build-tool/repository_inputs.go` under `isTestBootstrapInput` / `testBootstrapPaths` (with matching updates in `repository_inputs_test.go` and `warrant_grammar_inputs_test.go`) so edits to `code/specs/fixtures/test-bootstrap-v1/`, `code/scripts/tfv.py`, or `code/scripts/bootstrap_harness_conformance.py` re-trigger `swift/test-bootstrap`.
