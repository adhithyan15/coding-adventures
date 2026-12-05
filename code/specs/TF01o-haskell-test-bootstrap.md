# TF01o — Haskell Bootstrap Harness (L0) & Zero-Dependency Test Runner

**Status:** Specification (specs-first delivery under TF00, TF01, and VER00 §7.1).

**Parent:**
- [TF00 — Portable Test Framework](TF00-portable-test-framework.md)
- [TF01 — The Bootstrap Harness (L0), TFV, and the Run Protocol](TF01-bootstrap-harness.md)
- [VER00 — Verified Shipping Program](VER00-verified-shipping-program.md) (§2.1, §5, §7.1, §7.3)
- [VER05n — Haskell Property-Based Testing Engine](VER05n-haskell-pbt-engine.md)
- [TF01a — TypeScript Bootstrap Harness (L0)](TF01a-typescript-test-bootstrap.md)
- [TF01e — Dart Bootstrap Harness (L0)](TF01e-dart-test-bootstrap.md)
- [TF01f — Java Bootstrap Harness (L0)](TF01f-java-test-bootstrap.md)
- `code/specs/fixtures/test-bootstrap-v1/` (`cases.json`, `cases.tfv`)

---

## 1. Motivation and Boundary

`code/packages/haskell/test-bootstrap` already hosts the Haskell lane's deterministic PRNG (`Prng` with SplitMix64 and FNV-1a 64), Level 2 property-based testing engine (`Pbt.*`, VER05n), strict corpus JSON helpers (`CorpusJson.*`), and a TFV v1 validator (`Tfv.validate`, `Tfv.valid`). Previously, it lacked the **Level 0 bootstrap harness** of TF01: a typed TFV AST parser and canonical encoder, canonical IEEE-754 float64 bit equality, `shuffleOrder`, the closed 15-ID failure vocabulary, the `Suite`/`Ctx`/`runMain` TAP v14 run protocol, Level 1 `expect` matchers, and the 85-case `test-bootstrap-v1` self-corpus runner with `--sabotage always-pass`.

This specification completes TF01 Level 0 conformance in `code/packages/haskell/test-bootstrap` under these constraints:

1. **Zero External Runtime Dependencies:** Only GHC `base` and the GHC boot libraries already declared in `test-bootstrap.cabal` (`bytestring`, `containers`, `deepseq`, `stm`, `text`, plus `directory` and `filepath` in test suites and the standalone `self-corpus-runner` executable). No Hackage packages are added.
2. **100% Backward Compatibility:** All existing modules, exports, types, and tests in `CodingAdventures.TestBootstrap` (`Prng`, `Tfv.validate`, `Tfv.valid`, `Error`, `Util`, `CorpusJson.*`, `Pbt.*`) remain intact so both `spec` and `pbt-v1-conformance` continue to compile warning-free under `-Wall -Werror -fno-omit-yields` and pass unchanged.
3. **Pure Library Core:** The L0 verdict core, TFV AST/parser/encoder, PRNG, `Suite` evaluator, `Expect`, and `SelfCorpus` builder perform no filesystem, network, process, environment, or clock I/O. Only the standalone executable `self-corpus-runner` (`app/Main.hs`) locates and reads `code/specs/fixtures/test-bootstrap-v1/cases.tfv` from the repository checkout. `required_capabilities.json` retains `"capabilities": []`.
4. **Fast Standalone Sabotage Execution:** `self-corpus-runner` is built as an executable stanza in `test-bootstrap.cabal` and invoked directly via `cabal run -v0 self-corpus-runner` (after `cabal test all && cabal build all`) so `code/scripts/warrant_negctl.py` captures clean TAP v14 output without Cabal build chatter.

---

## 2. Package Architecture

Package root: `code/packages/haskell/test-bootstrap`

```text
code/packages/haskell/test-bootstrap/
  ├── BUILD                          # # needs-toolchain: python; cabal test all, cabal build all, self-corpus-runner, warrant_negctl.py
  ├── BUILD_windows                  # Windows parity recipe (# needs-toolchain: python)
  ├── cabal.project                  # packages: .
  ├── test-bootstrap.cabal           # Zero Hackage deps; -Wall -Werror -fno-omit-yields; lib + exe + 2 test suites
  ├── required_capabilities.json     # capabilities: []
  ├── README.md
  ├── CHANGELOG.d/
  │   └── ...                        # Sharded changelog entry for TF01o L0 + Level 1 matchers
  ├── app/
  │   └── Main.hs                    # Standalone `self-corpus-runner` executable
  ├── src/CodingAdventures/TestBootstrap/
  │   ├── Prng.hs                    # Existing SplitMix64/FNV-1a/subSeed + pure stepU64, stepBounded, shuffleOrder
  │   ├── Tfv.hs                     # Existing validate/valid + TfvValue, TfvRecord, parseFile, encode*, valuesEqual, f64 bit ops
  │   ├── L0.hs                      # Barrel re-exporting L0.Verdict, L0.Harness, L0.Expect, L0.SelfCorpus
  │   ├── L0/
  │   │   ├── Verdict.hs             # Closed 15-ID vocabulary, Verdict (Pass | Fail), deepEqual, errorIs
  │   │   ├── Harness.hs             # RunOptions, parseArgs, Ctx, Suite, Outcome, Summary, RunResult, yamlQuote, runSuite*, runMain*
  │   │   ├── Expect.hs              # Level 1 expect(...) / not_ matchers, ToTfv, HasLength, BootstrapAssertionError
  │   │   └── SelfCorpus.hs          # Pure 85-case test-bootstrap-v1 evaluator (all 8 ops)
  │   └── ...                        # Existing Error, Util, CorpusJson.*, Pbt.*, TestBootstrap (intact)
  └── test/
      ├── Spec.hs                    # Registers existing specs + L0Spec, ExpectSpec, SelfCorpusSpec
      ├── PrngSpec.hs                # Existing PRNG tests + shuffleOrder / pure SplitMix64 vector tests
      ├── JsonTfvSpec.hs             # Existing JSON/TFV tests + AST/encoder/equality/limits tests
      ├── L0Spec.hs                  # Failure IDs, TAP v14, bail-out, YAML escaping, CLI args, async/sync exceptions, I/O errors
      ├── ExpectSpec.hs              # Level 1 matcher & .not negation unit tests
      ├── SelfCorpusSpec.hs          # 85-case corpus replay + --sabotage always-pass set-equality check
      └── ...                        # Existing Conformance.hs, CorpusSpec.hs, etc. (intact)
```

---

## 3. PRNG Extensions (`CodingAdventures.TestBootstrap.Prng`)

`Prng` already implements `Rng`, `newRng`, `nextU64`, `bounded`, `boundedBig`, `defaultThreshold`, `fnv1a64`, `subSeed`, `goldenGamma`, and `mix`.

TF01o adds pure deterministic primitives built on the exact same `goldenGamma`, `mix`, and `defaultThreshold`:
- `stepU64 :: Word64 -> (Word64, Word64)` — advances SplitMix64 state by `goldenGamma` (wrapping modulo $2^{64}$) and returns `(mix s', s')`.
- `stepBounded :: Word64 -> Word64 -> (Word64, Word64)` — pure unbiased rejection sampler for `1 <= n <= 2^32` (and up to `2^64 - 1`, matching `bounded`): draws `x` from `stepU64` until `x >= defaultThreshold n`, returning `(x `mod` n, s')`. Throws `ArgumentError` if `n == 0` (via pure error or guarded callers).
- `shuffleOrder :: Word64 -> [Text] -> [Text]`:
  1. Sorts a copy of `ids` by **unsigned UTF-8 byte order** (`TE.encodeUtf8 a `compare` TE.encodeUtf8 b`), never UTF-16 order.
  2. Stores the sorted elements in a `Data.Sequence.Seq Text` and runs Fisher–Yates from `i = n - 1` down to `1`: draws `(j, s') = stepBounded (fromIntegral (i + 1)) s` starting from `s = runSeed` and swaps positions `i` and `j`.
  3. Returns the resulting list `[Text]`.

---

## 4. TFV v1 Typed AST, Strict Parser, Encoder, and Equality (`Tfv`)

### 4.1 Typed Value AST (`TfvValue`, `TfvRecord`)

```haskell
data TfvValue
  = TfvNull
  | TfvBool !Bool
  | TfvInt !Integer
  | TfvF64 !Word64
  | TfvBytes !B.ByteString
  | TfvText !Text
  | TfvList ![TfvValue]
  | TfvMap ![(TfvValue, TfvValue)]
  deriving (Eq, Show)

data TfvRecord = TfvRecord
  { recId :: !Text
  , recFields :: ![(Text, TfvValue)]
  }
  deriving (Eq, Show)
```

- `TfvInt`: arbitrary-precision Haskell `Integer` bounded to **1,000 decimal digits** (`maxIntDigits = 1000`, sign excluded).
- `TfvF64`: raw 64-bit IEEE-754 unsigned bit pattern (`Word64`, big-endian token notation `D<16 lowercase hex>`).
  - `doubleToF64Bits :: Double -> Word64` uses `GHC.Float.castDoubleToWord64` so `-0.0` (`0x8000000000000000`) and distinct NaN payloads are preserved bit-for-bit.
  - `f64BitsToDouble :: Word64 -> Double` uses `GHC.Float.castWord64ToDouble`.
- `TfvBytes`: raw `ByteString` (`X<lowercase even hex>`).
- `TfvText`: strict UTF-8 `Text` (`S<lowercase even hex>`).
- `TfvList`: ordered `[TfvValue]` (`L<n> ...`).
- `TfvMap`: ordered `[(TfvValue, TfvValue)]` (`M<n> ...`) with no two keys equal under `valuesEqual`.

### 4.2 Strict Parser (`parseFile`) and Validator (`validate`, `valid`)

`parseFile :: B.ByteString -> Either String [TfvRecord]` enforces every invariant of TF01 §2 and §8.1:
- Enforces `maxTfvInput` (1 MiB) and `maxTfvTokens` (200,000) CWE-400 bounds.
- Rejects invalid UTF-8 in the document (`Util.validUtf8`).
- Requires line 1 to be literally `tfv 1` (rejects empty input, single `\n`, BOM `U+FEFF`, `tfv 1\r`).
- Skips blank lines and `#` comment lines after line 1 while preserving 1-based line numbers (`\r` inside a `#` comment line is ignored; `\r` anywhere in a record line is rejected).
- Rejects leading, trailing, or doubled ASCII spaces, tabs, or non-ASCII whitespace.
- Enforces record ID `[A-Za-z0-9._/-]+` and file-wide uniqueness via `Data.Set.Set ByteString`.
- Enforces field name `[a-z][a-z0-9_]*` and per-record uniqueness, preserving field order.
- Enforces canonical non-negative counts `R<n>`, `L<n>`, `M<n>` (`0` or `[1-9][0-9]*`, at most 9 digits) without pre-allocating memory from untrusted counts.
- Enforces `I-?(0|[1-9][0-9]*)`, never `I-0` or `I007`, ASCII digits only, at most 1,000 digits.
- Enforces `D` with exactly 16 lowercase hex digits.
- Enforces `X` and `S` with even-length lowercase hex and strict UTF-8 decoding (`Util.validUtf8` + `TE.decodeUtf8`) for `S`.
- Enforces container nesting depth `<= 64` (outermost container is depth 1; depth 65 rejected).
- Enforces map key distinctness under `valuesEqual` (two distinct NaN payloads in the same map are rejected as duplicate keys).
- Enforces no trailing tokens after a record's fields.

`validate :: B.ByteString -> Either String ()` delegates to `parseFile` (discarding the parsed records), keeping `valid :: B.ByteString -> Bool` and all existing `JsonTfvSpec` tests compatible.

### 4.3 Canonical Encoder & Deep Equality

- `encodeValue :: TfvValue -> Text`, `encodeRecord :: TfvRecord -> Either String Text`, and `encodeFile :: [TfvRecord] -> Either String Text` serialize AST values back to canonical TFV token notation (`N`, `T`, `F`, `I<int>`, `D<16 lowercase hex>`, `X<hex>`, `S<utf8 hex>`, `L<n> ...`, `M<n> ...`), round-tripping parsed records byte-for-byte. `encodeRecord`/`encodeFile` validate record IDs, field names, duplicate fields, duplicate record IDs, integer digit bounds, and duplicate map keys.
- `canonicalF64Bits :: Word64 -> Word64` collapses every IEEE-754 NaN (`(bits .&. 0x7ff0000000000000) == 0x7ff0000000000000 && (bits .&. 0x000fffffffffffff) /= 0`) to `0x7ff8000000000000`, leaving `-0.0`, `+0.0`, infinities, and all finite bit patterns unchanged.
- `f64Equals :: Double -> Double -> Bool` compares `canonicalF64Bits (doubleToF64Bits a) == canonicalF64Bits (doubleToF64Bits b)`.
- `valuesEqual :: TfvValue -> TfvValue -> Bool` implements TF01 §3.1:
  - Different variants are never equal (`TfvInt 1` vs `TfvF64 0x3ff0000000000000`, `TfvBytes "a"` vs `TfvText "a"`).
  - `TfvNull`: equal.
  - `TfvBool`: boolean equality.
  - `TfvInt`: mathematical `Integer` equality.
  - `TfvF64`: `canonicalF64Bits` equality (`NaN == NaN`, `-0.0 /= +0.0`).
  - `TfvBytes`: exact `ByteString` equality.
  - `TfvText`: exact `Text` equality.
  - `TfvList`: same length and pairwise `valuesEqual`.
  - `TfvMap`: same length and every entry's key matches a unique `valuesEqual` key in the other map with `valuesEqual` values.

---

## 5. Verdict Core & Closed 15-ID Failure Vocabulary (`L0.Verdict`)

### 5.1 Closed Failure Vocabulary

| Group | IDs | Count |
|---|---|---|
| L0 (`l0FailureIds`) | `not-deep-equal`, `no-error`, `wrong-error`, `panic`, `corpus-mismatch`, `corpus-malformed` | 6 |
| PBT (`pbtFailureIds`, matching `Pbt.Types.failureIds`) | `property-counterexample`, `property-exhausted`, `property-timeout`, `property-panic` | 4 |
| Fuzz (`fuzzFailureIds`) | `fuzz-crash`, `fuzz-timeout`, `fuzz-oom`, `fuzz-leak`, `fuzz-panic` | 5 |

`registeredFailureIds :: [Text]` is the 15-element union. `isRegisteredFailureId :: Text -> Bool` checks membership in this closed 15-element set (`Set.member`). Note that `Pbt.Types.isFailureId` remains untouched for the 4 PBT IDs.

### 5.2 `Verdict`

```haskell
data Verdict
  = Pass
  | Fail !Text !Text
  deriving (Eq, Show)
```

Constructing `Fail` does **not** restrict the failure ID so that `Suite`/`runSuite` can enforce the closed 15-ID vocabulary at the TAP serialization boundary even for directly constructed `Fail` values.

Pure verdict functions:
- `deepEqual :: TfvValue -> TfvValue -> Verdict`: `Pass` if `valuesEqual actual expected`, else `Fail "not-deep-equal" ("expected " <> encodeValue expected <> ", got " <> encodeValue actual)`.
- `errorIs :: Maybe Text -> Text -> Verdict`:
  - `Nothing` -> `Fail "no-error" ("expected error " <> quoteDebug expectedId <> ", none raised")`
  - `Just r | r == expectedId` -> `Pass`
  - `Just r` -> `Fail "wrong-error" ("expected error " <> quoteDebug expectedId <> ", got " <> quoteDebug r)`

---

## 6. Run Protocol (`L0.Harness`)

1. **CLI Arguments (`parseArgs :: [String] -> Either String RunOptions`):**
   - `--seed <decimal u64>`: non-empty ASCII digits `['0'..'9']` only, parsed as `Integer` and range-checked `[0, 2^64 - 1]` (no silent wraparound on `2^64`). Leading zeros (`007`) are accepted; repeated `--seed` takes the last value; defaults to `0`.
   - `--sabotage always-pass`: sets `optSabotage = SabotageAlwaysPass`; any missing or other value is a usage error.
   - `--nocapture`: accepted and ignored for build-tool compatibility.
   - Any unknown flag or positional argument returns `Left <usage>`, causing `runMainWithArgs` / `runMain` to print usage to `stderr`, leave `stdout` empty, and exit with code `2`.
2. **Test Registration (`newSuite`, `addTest`):**
   - Test IDs must be non-empty and match `[A-Za-z0-9._/-]+` (ASCII only), with no duplicates.
   - Invalid or duplicate IDs are recorded as registration problems (`Bail out! <reason>`) emitted before any plan line or test execution, exiting `1`.
3. **TAP v14 Output & Upfront Flushed Plan:**
   - Emits UTF-8 LF lines: `TAP version 14`, `# tf-lane: haskell`, `# tf-seed: <seed>`.
   - Sorts IDs by unsigned UTF-8 byte order and shuffles with `Prng.shuffleOrder seed ids`.
   - Writes `1..<N>` and immediately **flushes** the output `Handle` (`hFlush outH`) before executing any test.
4. **Isolation & Panic Containment (`SomeException` vs `SomeAsyncException`):**
   - Each test receives `Ctx { ctxSeed = Prng.subSeed runSeed testId, ctxSabotage = optSabotage opts }`.
   - Test execution runs under `Pbt.Safe.tryRecoverable` and strictly forces the returned `Verdict` (`evaluate (forceVerdict v)`) inside the `tryRecoverable` block so lazy bottoms in `Fail` fields cannot escape.
   - Synchronous exceptions (`SomeException` not wrapping `SomeAsyncException`) are caught and converted to `Fail "panic" "the test panicked"` without copying the exception message into TAP output (VER00 §7.3).
   - Asynchronous exceptions (`SomeAsyncException`, e.g., `ThreadKilled`, `UserInterrupt`, `StackOverflow`, `HeapOverflow`, `System.Timeout`'s exception) are **rethrown** rather than swallowed, matching `Pbt.Safe` and VER05n §4.2.
   - Under `--sabotage always-pass`, `ctxDeepEqual` and `ctxErrorIs` return `Pass` while `ctxSeed`, exception containment, hand-constructed `Fail` values, and the serialization-boundary failure-ID check remain active.
5. **Serialization Boundary & YAML Escaping:**
   - Before emitting `not ok <n> - <id>` for `Fail fid msg`, `runSuiteWith` checks `isRegisteredFailureId fid`.
   - An unregistered ID immediately writes `Bail out! invalid failure id\n` and flushes `outH`, marks `sumBailed = True`, retains prior `sumPassed`/`sumFailed` counts (without counting the malformed verdict), stops the suite, and sets `sumExitCode = 1`, never printing the offending ID or message.
   - `yamlQuote :: Text -> Text` emits YAML 1.2 double-quoted scalars, escaping `"`, `\`, `\n`, `\r`, `\t`, and every character in `CorpusJson.Escape.needsEscape` (C0/DEL/C1 controls, `U+2028`, `U+2029`, `U+FEFF`, bidi controls, and invisible formatting) as `\uXXXX` (or `\UXXXXXXXX` above `U+FFFF`).
   - Any `IOException` writing or flushing TAP output propagates out of `runSuiteWith` and causes `runMainWithArgs` / `runMain` to exit `1`.
   - Exit codes: `0` when all tests pass and output flushes cleanly; `1` on any test failure, bail-out, or output write error; `2` on CLI usage error.

---

## 7. Level 1 Matchers (`L0.Expect`)

`expect :: a -> Expectation a` (with `not_ :: Expectation a -> Expectation a` inversion and `Data.Function.(&)` chaining) throws `BootstrapAssertionError` on mismatch:
- `toBe :: (Eq a, Show a) => a -> Expectation a -> IO ()` and `toBeF64 :: Double -> Expectation Double -> IO ()` (bit-exact `f64Equals`).
- `toEqual :: (ToTfv a, ToTfv b) => b -> Expectation a -> IO ()` (converts via `toTfv` and compares with `valuesEqual`, preserving `-0.0 /= +0.0` and `NaN == NaN`).
- `toBeTrue`, `toBeFalse`, `toBeNothing` (and `toBeNull`), `toBeJust`, `toBeLeft`, `toBeRight`, `toBeNaN`.
- `toBeGreaterThan`, `toBeGreaterThanOrEqual`, `toBeLessThan`, `toBeLessThanOrEqual`.
- `toBeCloseTo :: Double -> Int -> Expectation Double -> IO ()` (tolerance $10^{-\text{precision}} / 2$).
- `toContain`, `toContainText`, `toContainBytes`.
- `toHaveLength :: (HasLength a, Show a) => Int -> Expectation a -> IO ()`.
- `expectAction :: IO a -> Expectation (IO a)` with `toThrow`, `toThrowText`, and `toThrowMatching :: Exception e => (e -> Bool) -> Expectation (IO a) -> IO ()` (using `tryRecoverable` so asynchronous exceptions are never swallowed).

---

## 8. Self-Corpus & Negative Control (`L0.SelfCorpus`, `self-corpus-runner`)

`SelfCorpus.buildSelfCorpusSuite :: [TfvRecord] -> Suite` turns every record in `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (85 cases) into a named test covering all 8 `op`s: `deep_equal`, `error_is`, `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`, and `tfv_reject`. Missing or ill-typed fields fail with `corpus-malformed`; mismatched results fail with `corpus-mismatch`.

`app/Main.hs` (`self-corpus-runner`) parses `RunOptions`, walks up from `.` to locate `code/specs/fixtures/test-bootstrap-v1/cases.tfv`, parses it via `Tfv.parseFile`, builds the suite via `SelfCorpus.buildSelfCorpusSuite`, and invokes `runMain`.

`BUILD` and `BUILD_windows` both declare `# needs-toolchain: python` on line 1 and execute:
1. `cabal test all` (`spec` + `pbt-v1-conformance` + `L0Spec` + `ExpectSpec` + `SelfCorpusSpec`)
2. `cabal build all`
3. `cabal run -v0 self-corpus-runner` (exits 0, `1..85`, 85/85 `ok`)
4. `python[3] ../../../scripts/warrant_negctl.py -- cabal run -v0 self-corpus-runner -- --sabotage always-pass`

`haskell/test-bootstrap` is also registered under `isTestBootstrapInput` / `testBootstrapPaths` in `code/programs/go/build-tool/repository_inputs.go` so changes to `code/specs/fixtures/test-bootstrap-v1/`, `code/scripts/tfv.py`, or `code/scripts/bootstrap_harness_conformance.py` re-trigger `haskell/test-bootstrap`.
