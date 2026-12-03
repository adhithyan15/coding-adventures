# TF01p — Lua Bootstrap Harness (L0), TFV AST/Encoder, TAP v14 Runner, and Level 1 Matchers

**Status:** Draft (Implementation follows in the next commit on this branch).

**Parent:** [TF00](TF00-portable-test-framework.md), [TF01](TF01-bootstrap-harness.md), [VER05o](VER05o-lua-pbt-engine.md), [VER06p](VER06p-lua-fuzz-engine.md), [VER00 §7.1–§7.3](VER00-verified-shipping-program.md). Plan: [polyglot-testing-tooling](VER-BACKLOG.d/polyglot-testing-tooling.md), item `PT-LUA-L0` (`TF01-LUA`).

This specification defines the Lua 5.4 implementation of the Level 0 bootstrap harness (`TF01`) and Level 1 `expect` assertion helpers inside `code/packages/lua/test_bootstrap`. The package already hosts the Lua lanes of the Level 2 property engine (`VER05o`) and coverage-guided fuzz engine (`VER06p`); this specification adds full `TF01` L0 conformance on top of its existing `SplitMix64`, `FNV-1a 64`, `Canon`, and `Int` primitives while keeping every existing PBT and fuzz export 100% backward compatible.

---

## 1. Boundary, Dependencies, and Compatibility

1. **Zero third-party runtime dependencies.** All production modules under `src/coding_adventures/test_bootstrap/` and the standalone CLI `bin/self_corpus_runner.lua` rely strictly on the Lua 5.4 standard library (`string.pack`/`string.unpack`, `utf8.len`/`utf8.codes`, `math.ult`/`math.type`, `table`, `io`, `os`). `busted`, `luacheck`, and `luacov` are test/CI-only tools.
2. **100% backward compatibility.** All existing exports on `require("coding_adventures.test_bootstrap")` (`Int`, `Prng`, `Limits`, `FailureIds`, `Hooks`, `Budget`, `Gen`, `Gens`, `Shrink`, `Runner`, `Safe`, `Canon`, `StrictJson`, `Values`, `Tfv`, `Corpus`, `Fuzz`, `VERSION`) keep their exact signatures and semantics. In particular:
   - `Tfv.validate(text)` and `Tfv.valid(text)` preserve their return conventions (`true` / `false, message`, and `Tfv.MAX_INPUT` = 1 MiB).
   - `FailureIds.ALL` and `FailureIds.is_failure_id(id)` remain the 4 PBT failure IDs required by `pbt-v1`; `Fuzz.FailureIds` remains the 5 fuzz failure IDs required by `fuzz-v1`.
3. **Full `TF01` self-corpus conformance.** Replays all 85 records in `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (`deep_equal`, `error_is`, `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`, `tfv_reject`) and passes negative controls under `--sabotage always-pass` via `code/scripts/warrant_negctl.py`.
4. **Capabilities.** Core L0 modules (`tfv`, `verdict`, `prng`, `expect`, `self_corpus`) perform no filesystem, network, clock, or environment I/O. `harness.run_main` writes TAP v14 to `io.stdout` and diagnostics to `io.stderr`. The standalone CLI `bin/self_corpus_runner.lua` reads `code/specs/fixtures/test-bootstrap-v1/cases.tfv`. `required_capabilities.json` retains the existing `time:read` (`os.clock()`) capability needed by `VER06p`.

---

## 2. Package Architecture

Package root: `code/packages/lua/test_bootstrap` (build-tool name: `lua/test_bootstrap`, rockspec: `coding-adventures-test-bootstrap-0.1.0-1.rockspec`).

| File / Module | Role |
|---|---|
| `src/.../tfv.lua` (`Tfv`) | Existing `validate`/`valid` plus TFV v1 typed AST (`Value`), strict `parse_file`, canonical `encode`/`encode_record`/`encode_file`, IEEE-754 bit helpers, `canonical_f64`, and `values_equal` (TF01 §2, §3.1) |
| `src/.../prng.lua` (`Prng`) | Existing `SplitMix64`, `FNV-1a 64`, `bounded`, `sub_seed`, plus `Prng.shuffle_order(seed, ids)` using byte-order sort + Fisher-Yates (TF01 §5.1, §5.2) |
| `src/.../verdict.lua` (`Verdict`) | Closed 15-ID failure vocabulary (`L0_FAILURE_IDS`, `REGISTERED_FAILURE_IDS`, `is_registered_failure_id`), `Pass`/`Fail` constructors, `deep_equal`, and `error_is` (TF01 §3, §5.3) |
| `src/.../harness.lua` (`Harness`) | `LANE = "lua"`, `USAGE_EXIT = 2`, `parse_args`, `Ctx`, `Suite`, `run_main`, YAML double-quoted escaping, `Bail out!` guards, and write-error propagation (TF01 §5.2, §5.3, §6) |
| `src/.../expect.lua` (`Expect`) | Level 1 `expect(actual)` matchers and assertion helpers built on `Tfv.values_equal` and `Tfv.float_to_bits` |
| `src/.../self_corpus.lua` (`SelfCorpus`) | Pure evaluator for `test-bootstrap-v1` TFV records (`check_record`, `build_suite`, `evaluate_tfv`) |
| `src/.../init.lua` | Re-exports `Verdict`, `Harness`, `Expect`, `SelfCorpus` alongside all existing `VER05o`/`VER06p` exports |
| `bin/self_corpus_runner.lua` | Standalone CLI running all 85 `cases.tfv` tests via `Harness.run_main` with `--seed` and `--sabotage always-pass` |

---

## 3. TFV v1 Typed AST, Strict Parser, and Canonical Encoder (`tfv.lua`)

### 3.1 Value AST

Each TFV v1 value is a tagged Lua table:

| Kind | Lua representation | Canonical TFV token |
|---|---|---|
| `null` | `{ kind = "null" }` | `N` |
| `bool` | `{ kind = "bool", value = true \| false }` | `T` / `F` |
| `int` | `{ kind = "int", text = "<canonical decimal>" }` | `I<text>` |
| `f64` | `{ kind = "f64", bits = <64-bit integer word> }` | `D<16 lowercase hex>` |
| `bytes` | `{ kind = "bytes", value = "<raw byte string>" }` | `X<even lowercase hex>` |
| `text` | `{ kind = "text", value = "<valid UTF-8 string>" }` | `S<even lowercase hex>` |
| `list` | `{ kind = "list", items = { v1, ... } }` | `L<n> ...` |
| `map` | `{ kind = "map", entries = { { k1, v1 }, ... } }` | `M<n> ...` |

### 3.2 Arbitrary-Precision Integers

- Integers are stored in `Value.int` as **canonical decimal strings**: optional `-`, followed by `0` or `[1-9][0-9]*`, never `-0`, and at most **1,000 digits** excluding sign (`Tfv.MAX_INT_DIGITS`).
- Keeping integers as canonical decimal strings makes equality (`a.text == b.text`) exact and $O(n)$ up to 1,000 digits without 64-bit overflow or float coercion, while `Tfv.int_to_u64(val)` and `Int.parse(val.text)` convert to `u64` words or `Int` limbs when needed by `SplitMix64`, `fnv1a64`, `shuffle`, and `sub_seed`.

### 3.3 Canonical IEEE-754 Float64 Bit Equality

Lua 5.4 provides IEEE-754 double-precision packing in its standard `string` library:

- `Tfv.float_to_bits(x)`: `string.unpack(">I8", string.pack(">d", x))` produces the exact 64-bit unsigned pattern stored in a Lua 64-bit integer word.
- `Tfv.bits_to_float(bits)`: `string.unpack(">d", string.pack(">I8", bits))`.
- `Tfv.canonical_f64(bits)`: extracts the 11-bit exponent `(bits >> 52) & 0x7FF` and 52-bit mantissa `bits & ((1 << 52) - 1)`. If `exponent == 0x7FF` and `mantissa ~= 0`, returns `0x7FF8000000000000` (canonical quiet NaN). Every other pattern—including `-0.0` (`0x8000000000000000`), `+0.0` (`0x0000000000000000`), `+inf`, and `-inf`—is returned unchanged.

### 3.4 Strict Parsing & Encoding Rules

`Tfv.parse_file(text)` returns `records` on success or `nil, TfvError` on failure (with `err.line`, `err.message`, and `__tostring` formatting `"line <n>: <message>"`). It enforces every `TF01 §2` and `§8.1` rule:

- Document must be valid UTF-8 (`utf8.len(text)`), have no BOM (`U+FEFF`) on line 1, and start with exact header `tfv 1`. Optional single trailing `\n`.
- Blank lines and `#` comment lines are skipped; line numbers remain 1-based.
- Record lines must contain no `\r`, no leading/trailing/doubled spaces, a valid `[A-Za-z0-9._/%-]+` unique record ID, `R<n>` canonical count, and `n` distinct `[a-z][a-z0-9_]*` fields with no trailing tokens.
- Counts `R<n>`, `L<n>`, `M<n>` must be `0` or `[1-9][0-9]*` fitting safely in Lua's count limit without pre-allocating memory from untrusted counts.
- `S<hex>` validates strict UTF-8 via `utf8.len`; `D<hex>` requires exactly 16 lowercase hex digits; `X<hex>` requires even-length lowercase hex; `I<int>` enforces canonical form and `<= 1000` digits.
- Nesting limit `Tfv.MAX_DEPTH = 64`: outermost container is depth 1; depth 65 is rejected.
- Map keys are checked pairwise using `Tfv.values_equal` during parsing, rejecting duplicate NaN keys regardless of payload bits.
- `Tfv.encode`, `Tfv.encode_record`, and `Tfv.encode_file` produce canonical single-space-delimited TFV v1 text that round-trips every accepted record byte for byte.

---

## 4. Verdict Core & Closed 15-ID Failure Vocabulary (`verdict.lua`)

### 4.1 Closed Vocabulary (TF01 §5.3)

`Verdict.L0_FAILURE_IDS` defines the 6 Level 0 IDs:
`not-deep-equal`, `no-error`, `wrong-error`, `panic`, `corpus-mismatch`, `corpus-malformed`.

`Verdict.REGISTERED_FAILURE_IDS` is the closed 15-ID union:
- L0 (6): `not-deep-equal`, `no-error`, `wrong-error`, `panic`, `corpus-mismatch`, `corpus-malformed`
- PBT (4, `VER05`): `property-counterexample`, `property-exhausted`, `property-timeout`, `property-panic`
- Fuzz (5, `VER06`): `fuzz-crash`, `fuzz-timeout`, `fuzz-oom`, `fuzz-leak`, `fuzz-panic`

`Verdict.is_registered_failure_id(id)` returns `true` iff `type(id) == "string"` and `id` is an exact member of the 15-ID set (also mirrored on `FailureIds.L0_FAILURE_IDS`, `FailureIds.REGISTERED_FAILURE_IDS`, and `FailureIds.is_registered_failure_id` without altering `FailureIds.ALL` or `FailureIds.is_failure_id`).

### 4.2 Pure Verdict Functions (TF01 §3)

- `Verdict.pass()` returns `{ status = "pass" }`.
- `Verdict.fail(failure_id, message)` returns `{ status = "fail", failure_id = failure_id, message = message }`.
- `Verdict.deep_equal(actual, expected)`: returns `Verdict.pass()` if `Tfv.values_equal(actual, expected)`, else `Verdict.fail("not-deep-equal", "expected " .. Tfv.encode(expected) .. ", got " .. Tfv.encode(actual))`.
- `Verdict.error_is(raised, expected_id)`:
  - `raised == nil` -> `Verdict.fail("no-error", ...)`
  - `raised == expected_id` -> `Verdict.pass()`
  - otherwise -> `Verdict.fail("wrong-error", ...)`

---

## 5. Run Protocol, Determinism, and TAP v14 (`prng.lua`, `harness.lua`)

### 5.1 Deterministic Shuffle (`Prng.shuffle_order`)

1. Copy `ids` and sort by exact UTF-8 byte order using `Canon.byte_less` (never locale-dependent `<`).
2. Seed `Prng.new(seed)` and perform Fisher-Yates from `i = #order` down to `2` (0-based `n - 1` down to `1`): draw `j = rng:bounded(i) + 1`, swap `order[i]` and `order[j]`.

### 5.2 Runner (`Harness.Suite`, `Harness.Ctx`, `Harness.parse_args`, `Harness.run_main`)

- **`parse_args(args)`**: accepts `--seed <ascii digits u64>` (parsed via `Int.parse` and checked `<= 2^64 - 1`, last `--seed` wins), `--sabotage always-pass`, and `--nocapture` (ignored). Any other argument or invalid value returns `nil, err` and causes `run_main` to print usage to stderr and exit with `2` (`USAGE_EXIT`) without writing to stdout.
- **`Ctx`**: constructed per test with `ctx.seed = Prng.sub_seed(run_seed, id)` and `ctx.sabotage = sabotage`. `ctx:deep_equal(actual, expected)` and `ctx:error_is(raised, expected_id)` return `Verdict.pass()` when `ctx.sabotage` is true, and delegate to `Verdict` otherwise.
- **`Suite:add(id, fn)`**: registers `(id, fn)`. Registration errors (empty ID, character outside `[A-Za-z0-9._/-]`, duplicate ID) are recorded and emit `Bail out! <reason>` before `1..N` or any test executes.
- **`Suite:run(options, writer)` / `Suite:run_recorded(options, writer)`**:
  1. Emits `TAP version 14`, `# tf-lane: lua`, `# tf-seed: <seed>`.
  2. If registration problems exist, emits `Bail out! ...`, marks `summary.bailed = true`, returns `exit_code = 1`.
  3. Sorts IDs by byte order, writes `1..<N>\n` and flushes `writer` **before** running any test.
  4. Shuffles IDs with `Prng.shuffle_order(seed, sorted_ids)` and runs each callback inside `pcall`.
  5. Escaping errors/panics become `Verdict.fail("panic", "the test panicked")` without copying the error message into TAP. Returning a non-verdict value from a callback is treated as `Verdict.fail("panic", "the test did not return a verdict")`.
  6. **Serialization-boundary vocabulary check:** before writing a failing test's `not ok` line or YAML, checks `Verdict.is_registered_failure_id(verdict.failure_id)`. If unregistered, emits `Bail out! invalid failure id`, marks `summary.bailed = true`, does not count the invalid verdict as passed or failed, and stops immediately (`exit_code = 1`).
  7. Failing tests emit YAML `---`, double-quoted `failure_id` and `message` via `Harness.yaml_quote` (escaping `\`, `"`, `\n`, `\r`, `\t`, all C0/DEL/C1 controls, U+2028, U+2029, U+FEFF), and `...`.
  8. Write/flush errors from `writer` propagate so broken stdout produces exit code `1`.

---

## 6. Level 1 Matchers (`expect.lua`)

`Expect.expect(actual)` provides ergonomic unit-test assertions built on `Tfv.values_equal` and `Tfv.float_to_bits`, with negation via `.is_not` (since `not` is a Lua reserved keyword):

- Identity / Equality: `to_be(expected)` (exact Lua `rawequal` plus IEEE-754 bit identity for floats so `-0.0 ~= +0.0` and `NaN == NaN`), `to_equal(expected)`, `to_strict_equal(expected)` (deep equality via `Expect.to_value` + `Tfv.values_equal`).
- Predicates: `to_be_truthy()`, `to_be_falsy()`, `to_be_nil()`, `to_be_defined()`, `to_be_nan()`.
- Numeric order & tolerance: `to_be_greater_than(n)`, `to_be_greater_than_or_equal(n)`, `to_be_less_than(n)`, `to_be_less_than_or_equal(n)`, `to_be_close_to(expected, precision)`.
- Collections & strings: `to_contain(item)` (substring for strings, deep-equal element in sequence tables), `to_have_length(len)`.
- Errors: `to_throw(expected_pattern?)` (via `pcall`).

---

## 7. Verification and Negative Controls

1. `busted` runs all `tests/test_*.lua` suites including unit tests for `tfv`, `verdict`, `harness`, `expect`, `self_corpus` (all 85 cases + per-op corruptions + L0 protocol contracts + CLI tests), and all existing `pbt-v1` (25/25) and `fuzz-v1` (25/25 + 820 Go vectors) suites.
2. `luacov` measures production coverage across `src/coding_adventures/test_bootstrap/**/*.lua` at `>= 95%`.
3. `lua bin/self_corpus_runner.lua` replays all 85 cases of `code/specs/fixtures/test-bootstrap-v1/cases.tfv` and exits `0`.
4. `python3 ../../../scripts/warrant_negctl.py -- lua bin/self_corpus_runner.lua --sabotage always-pass` proves negative failure detection on both Unix (`BUILD`) and Windows (`BUILD_windows`, declaring `# needs-toolchain: python`).
5. `lua/test_bootstrap` is registered as a consumer of `isTestBootstrapInput` (`testBootstrapPaths`) in `code/programs/go/build-tool/repository_inputs.go` and its tests.
