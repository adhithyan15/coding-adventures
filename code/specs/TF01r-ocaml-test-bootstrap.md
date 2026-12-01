# TF01r — OCaml Bootstrap Harness (L0) & Zero-Dependency Test Runner

**Status:** Specification (specs-first delivery under TF00, TF01, and VER00 §7.1).

**Parent:**
- [TF00 — Portable Test Framework](TF00-portable-test-framework.md)
- [TF01 — The Bootstrap Harness (L0), TFV, and the Run Protocol](TF01-bootstrap-harness.md)
- [VER00 — Verified Shipping Program](VER00-verified-shipping-program.md) (§2.1, §5, §7.1, §7.3)
- [VER05q — OCaml Property-Based Testing Engine](VER05q-ocaml-pbt-engine.md)
- [TF01a — TypeScript Bootstrap Harness (L0)](TF01a-typescript-test-bootstrap.md)
- [TF01e — Dart Bootstrap Harness (L0)](TF01e-dart-test-bootstrap.md)
- [TF01f — Java Bootstrap Harness (L0)](TF01f-java-test-bootstrap.md)
- `code/specs/fixtures/test-bootstrap-v1/` (`cases.json`, `cases.tfv`)

---

## 1. Motivation and Boundary

`code/packages/ocaml/test-bootstrap` (opam package `coding-adventures-test-bootstrap`, Dune library `coding_adventures_test_bootstrap`) already hosts the OCaml lane's Level 2 property-based testing engine (VER05q: `Bigint`, `Prng`, `Budget`, `Shrink`, `Gen`, `Runner`, `Canon`, `Safe`, `Strict_json`, `Corpus`) and a TFV v1 validator (`Tfv.validate` / `Tfv.valid`). Previously, it lacked the **Level 0 bootstrap harness** of TF01: typed TFV AST parsing and canonical encoding, canonical IEEE-754 float64 bit equality, `Prng.shuffle_order`, the closed 15-ID failure vocabulary, `Verdict`, the `Harness` TAP v14 run protocol (`lane = "ocaml"`), Level 1 `Expect` matchers, and the 85-case `test-bootstrap-v1` self-corpus runner with `--sabotage always-pass`.

This specification completes TF01 Level 0 conformance in `code/packages/ocaml/test-bootstrap` under these invariants:

1. **Zero External Runtime Dependencies:** The library and standalone runner depend solely on the OCaml 5.2.1 standard library (`Stdlib`, including `Int64`, `String`, `Buffer`, `In_channel`, `Out_channel`, `Sys`, `Printexc`). No `unix`, no `threads`, and no `zarith` runtime dependencies are used. `alcotest`, `bisect_ppx`, and `ocamlformat` remain test/dev-only.
2. **100% Backward Compatibility:** All existing VER05q modules, signatures, exports (`Bigint`, `Prng`, `Error`, `Val`, `Escape`, `Canon`, `Safe`, `Types`, `Budget`, `Shrink`, `Gen`, `Runner`, `Strict_json`, `Tfv.validate`, `Tfv.valid`, `Tfv.max_input`, `Tfv.max_tokens`, `Tfv.is_lower_hex_even`, `Tfv.unhex`, `Values`, `Corpus`), and all 64 existing Alcotest suites remain intact and passing.
3. **Pure Library Core & Capability Boundary:** `Tfv`, `Prng`, `Verdict`, `Harness` (when given explicit output functions/channels), `Expect`, and `Self_corpus` perform zero filesystem, network, process, environment, or clock I/O. Only `Harness.run_main` writes TAP output to `stdout`/`stderr` (`stdout:write`), `bin/self_corpus_runner.ml` locates and reads `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (`fs:list`, `fs:read`, `stdout:write`), and `test/` uses `Domain.spawn` (`thread:spawn`). `required_capabilities.json` declares these capabilities and passes `ocaml/ca-capability-analyzer`.
4. **Bit-Exact Deep Equality & Arbitrary-Precision Integers:** Canonical IEEE-754 float64 bit comparison via `Int64.bits_of_float` / `Int64.float_of_bits` (all NaNs compare equal; `-0.0` does not equal `+0.0`), exact `Bigint.t` integer comparison up to 1,000 digits, distinct `Bytes` vs `Text`, ordered `List`, and order-insensitive `Map`.
5. **Deterministic Run Protocol & TAP v14:** Byte-order sorting (`String.compare`), Fisher-Yates shuffle with `SplitMix64(run_seed)`, isolated per-test `sub_seed`, exception containment without leaking exception text into TAP, closed 15-ID failure vocabulary enforced at the TAP serialization boundary (`Bail out! invalid failure id`), YAML double-quoted escaping, upfront flushed `1..N` plan, and exit codes `0` / `1` / `2`.
6. **Ergonomic Level 1 Matchers:** `Expect.expect` with `Expect.not_` negation built on TF01 deep equality and typed OCaml assertions.
7. **Self-Corpus Replay & Sabotage Proof:** Standalone `bin/self_corpus_runner.ml` replaying all 85 cases in `code/specs/fixtures/test-bootstrap-v1/cases.tfv`, plus `--sabotage always-pass` verified externally by `code/scripts/warrant_negctl.py`.

---

## 2. Package Architecture

Package root: `code/packages/ocaml/test-bootstrap`
Opam package: `coding-adventures-test-bootstrap`
Library name: `coding_adventures_test_bootstrap`

```text
code/packages/ocaml/test-bootstrap/
  ├── dune-project                        # Dune 3.16, package metadata
  ├── coding-adventures-test-bootstrap.opam
  ├── .ocamlformat                        # OCaml 5.2 formatting profile
  ├── .gitignore                          # _build/, _opam/, bisect*.coverage, _coverage/
  ├── BUILD                               # # needs-toolchain: python; fmt, build, self-corpus, negctl, conformance, bisect_ppx
  ├── BUILD_windows                       # Windows parity recipe (# needs-toolchain: python)
  ├── required_capabilities.json          # thread:spawn (tests), fs:list + fs:read (bin runner), stdout:write (CLI/Harness.run_main)
  ├── README.md
  ├── CHANGELOG.d/
  ├── src/
  │   ├── dune                            # Library coding_adventures_test_bootstrap + bisect_ppx
  │   ├── bigint.ml / .mli                # Existing arbitrary-precision signed integers
  │   ├── prng.ml / .mli                  # Existing SplitMix64, FNV-1a, sub_seed + bounded_strict, shuffle_order
  │   ├── tfv.ml / .mli                   # Existing validate/valid + AST (value, record), parse_file, encode_*, values_equal, f64 ops
  │   ├── verdict.ml / .mli               # Closed 15-ID failure vocabulary, Verdict.t, deep_equal, error_is
  │   ├── harness.ml / .mli               # Ctx, suite, options, parse_args, yaml_quote, run, run_main (lane = "ocaml")
  │   ├── expect.ml / .mli                # Level 1 expect matchers & Assertion_error
  │   ├── self_corpus.ml / .mli           # Pure 85-case test-bootstrap-v1 evaluator & build_suite
  │   └── ...                             # Existing VER05q modules (budget, canon, corpus, error, escape, gen, runner, safe, shrink, strict_json, types, val, values)
  ├── bin/
  │   ├── dune                            # Executable self_corpus_runner + bisect_ppx
  │   └── self_corpus_runner.ml           # Standalone CLI locating & replaying test-bootstrap-v1/cases.tfv
  └── test/
      ├── dune                            # Test runner test_test_bootstrap
      ├── corpus_data.ml                  # Embedded pbt-v1/cases.json
      ├── vectors.ml                      # Existing PRNG/PBT test vectors
      └── test_test_bootstrap.ml          # Existing 64 VER05q tests + new TF01 L0, TFV, CLI, negative control, and Expect tests
```

---

## 3. PRNG Extensions (`Prng`)

`Prng` already provides `create`, `next_u64`, `bounded_u64`, `bounded`, `bounded_int`, `bounded_big`, `fnv1a64`, and `sub_seed`.

TF01r adds:

- `val bounded_strict : t -> int64 -> int64`
  Enforces TF01 §5.1 / §8.5 (`1 <= n <= 2^32` interpreted unsigned, raising `Error.Argument_error` when `Int64.unsigned_compare n 1L < 0 || Int64.unsigned_compare n 0x1_0000_0000L > 0`) and delegates to `bounded_u64`.
- `val shuffle_order : int64 -> string list -> string list`
  1. Copies and sorts `ids` lexicographically by unsigned UTF-8 byte order (`List.sort String.compare`).
  2. Runs Fisher-Yates from `i = n - 1` down to `1`: draws `j = Int64.to_int (bounded_strict rng (Int64.of_int (i + 1)))` using `Prng.create run_seed` and swaps `arr.(i)` and `arr.(j)`.
  3. Returns `Array.to_list arr`.

---

## 4. TFV v1 Typed AST, Strict Parser, Encoder, and Equality (`Tfv`)

### 4.1 Typed Value AST (`Tfv.value` & `Tfv.record`)

```ocaml
type value =
  | Null
  | Bool of bool
  | Int of Bigint.t
  | F64 of int64
  | Bytes of string
  | Text of string
  | List of value list
  | Map of (value * value) list

type record = { id : string; fields : (string * value) list }
```

- `Null` (`N`)
- `Bool` (`T`, `F`)
- `Int` (`I<int>`): arbitrary-precision `Bigint.t`, matching `^-?(0|[1-9][0-9]*)$`, rejecting `I-0`, leading zeros (`I007`), non-ASCII digits, and digit counts exceeding `1000` (sign excluded).
- `F64` (`D<16 hex>`): exact 64-bit IEEE-754 bit pattern stored in `int64`. `f64_bits_of_float` converts via `Int64.bits_of_float`, `float_of_f64_bits` converts via `Int64.float_of_bits`, and `D<16 hex>` parses raw unsigned 64-bit hex directly into `int64` without float conversion.
- `Bytes` (`X<hex>`): raw byte sequence stored as an OCaml `string` decoded from even-length lowercase hex (`X` for empty).
- `Text` (`S<hex>`): valid UTF-8 `string` decoded from even-length lowercase hex (`S` for empty).
- `List` (`L<n> v1 ... vn`): ordered `value list`.
- `Map` (`M<n> k1 v1 ... kn vn`): ordered `(value * value) list` preserving file order; rejects any duplicate key under `values_equal`.

### 4.2 Strict Parser (`Tfv.parse_file`) and Validator (`Tfv.validate`)

`Tfv.parse_file : string -> (record list, string) result` parses a TFV v1 document into `record list` or returns `Error reason` (including 1-based `line <n>: ...` diagnostics) on any violation of TF01 §2 and §8.1:

- Enforces `max_input` (`1_048_576` bytes), `max_tokens` (`200_000`), `max_depth` (`64`), and `max_int_digits` (`1_000`).
- Rejects non-UTF-8 input (`String.is_valid_utf_8`), missing header, leading BOM (`U+FEFF`), CRLF header (`tfv 1\r`), empty input, single `\n`, and `\r` anywhere in a record line (`#` comment lines and blank lines after line 1 are skipped whole while still counting 1-based line numbers).
- Rejects leading, trailing, or doubled spaces (`String.split_on_char ' '` producing `""`), tabs, and non-ASCII whitespace.
- Enforces record ID `[A-Za-z0-9._/-]+` and uniqueness across the file in linear time (`Hashtbl`).
- Enforces field name `[a-z][a-z0-9_]*` and uniqueness within each record.
- Enforces `R<n>`, `L<n>`, `M<n>` canonical non-negative counts (`0` or `[1-9][0-9]*`, at most 9 digits) without pre-allocating memory from untrusted counts.
- Enforces `I-?(0|[1-9][0-9]*)`, never `I-0` or `I007`, ASCII digits only, at most 1,000 digits.
- Enforces `D` with exactly 16 lowercase hex digits.
- Enforces `X` and `S` with even-length lowercase hex, and strict UTF-8 validation (`String.is_valid_utf_8`) on `S` (rejecting overlongs, surrogates, code points above `U+10FFFF`, truncated sequences, and stray continuation bytes, while accepting NUL and `U+FFFE`/`U+FFFF`).
- Enforces container nesting depth `<= 64` (outermost container is depth 1; depth 65 rejected).
- Enforces map key distinctness under `values_equal` in linear time via `canonical_key` (so two NaNs with different payloads are rejected as duplicate keys).
- Enforces no trailing tokens after a record's fields.

`Tfv.validate : string -> (unit, string) result` delegates to `parse_file` and discards the parsed records (`Result.map ignore`), preserving `Tfv.valid` and all existing validator diagnostics and tests.

### 4.3 Canonical Encoder & Deep Equality

- `encode_value : value -> string`, `encode_record : record -> string`, `encode_file : record list -> string` serialize AST values back to canonical TFV lines (`N`, `T`, `F`, `I<int>`, `D<16 lowercase hex>`, `X<hex>`, `S<utf8 hex>`, `L<n> ...`, `M<n> ...`) such that re-encoding parsed records reproduces each input record line byte-for-byte.
- `canonical_f64 (bits : int64) : int64`: if exponent bits `(bits land 0x7ff0_0000_0000_0000L) = 0x7ff0_0000_0000_0000L` and mantissa `(bits land 0x000f_ffff_ffff_ffffL) <> 0L`, returns `0x7ff8_0000_0000_0000L` (canonical quiet NaN); otherwise returns `bits` unchanged (keeping `-0.0` distinct from `+0.0`).
- `f64_equal a b = Int64.equal (canonical_f64 a) (canonical_f64 b)`.
- `values_equal : value -> value -> bool` implements TF01 §3.1:
  - Different constructors never compare equal (`Int` vs `F64`, `Bytes` vs `Text`).
  - `Null`: equal.
  - `Bool`: boolean equality.
  - `Int`: `Bigint.equal`.
  - `F64`: `f64_equal`.
  - `Bytes` / `Text`: `String.equal` within the same constructor.
  - `List`: same length and pairwise `values_equal`.
  - `Map`: same entry count and bijective `values_equal` match on `(key, value)` pairs regardless of entry order.

---

## 5. Verdict Core & Closed 15-ID Failure Vocabulary (`Verdict`)

### 5.1 Failure Vocabulary

| Layer | Registered IDs | Count |
|---|---|---|
| L0 Core & Runner (`l0_failure_ids`) | `not-deep-equal`, `no-error`, `wrong-error`, `panic`, `corpus-mismatch`, `corpus-malformed` | 6 |
| L2 Property (`pbt_failure_ids` / `Types.failure_ids`) | `property-counterexample`, `property-exhausted`, `property-timeout`, `property-panic` | 4 |
| L3 Fuzz (`fuzz_failure_ids`) | `fuzz-crash`, `fuzz-timeout`, `fuzz-oom`, `fuzz-leak`, `fuzz-panic` | 5 |

`registered_failure_ids` is the 15-element union in canonical order. `is_registered_failure_id : string -> bool` returns `true` iff the candidate is an exact member of `registered_failure_ids`.

### 5.2 `Verdict.t` and Pure Core Functions

```ocaml
type t =
  | Pass
  | Fail of { failure_id : string; message : string }
```

Constructing `Fail` does **not** validate `failure_id` so that `Harness` can enforce the closed vocabulary at the TAP serialization boundary even for caller-constructed `Fail` values.

- `deep_equal actual expected`: `Pass` if `Tfv.values_equal actual expected`, else `Fail { failure_id = "not-deep-equal"; message = Printf.sprintf "expected %s, got %s" (Tfv.encode_value expected) (Tfv.encode_value actual) }`.
- `error_is raised expected_id`:
  - `None` -> `Fail { failure_id = "no-error"; message = Printf.sprintf "expected error %S, none raised" expected_id }`
  - `Some id when String.equal id expected_id` -> `Pass`
  - `Some id` -> `Fail { failure_id = "wrong-error"; message = Printf.sprintf "expected error %S, got %S" expected_id id }`.

---

## 6. Run Protocol (`Harness`)

1. **CLI Arguments (`Harness.parse_args`):**
   - `--seed <decimal u64>`: ASCII digits `[0-9]+` only, fitting unsigned 64-bit `[0, 2^64 - 1]` (checked via `Bigint` against `2^64 - 1` before `Bigint.to_int64_wrap`). Leading zeros (`007`) are accepted; repeated `--seed` keeps the last value; defaults to `0L`.
   - `--sabotage always-pass`: enables sabotage mode; any other value or missing value raises `Usage_error`.
   - `--nocapture`: accepted and ignored.
   - Any unknown flag or positional token raises `Usage_error`, causing `run_main` to write diagnostics to `stderr`, write nothing to `stdout`, and return exit code `2`.
2. **Test Registration (`Harness.create_suite`, `Harness.add`):**
   - Test IDs must be non-empty and match `[A-Za-z0-9._/-]+`, with no duplicates.
   - Invalid or duplicate IDs are recorded on the suite and emitted as `TAP version 14`, `# tf-lane: ocaml`, `# tf-seed: <seed>`, `Bail out! <reason>` before emitting any plan or running any test, returning exit code `1`.
3. **TAP v14 Output & Upfront Flushed Plan:**
   - Emits `TAP version 14`, `# tf-lane: ocaml`, `# tf-seed: <unsigned u64>`.
   - Sorts IDs by `String.compare` and shuffles via `Prng.shuffle_order opts.seed ids`.
   - Emits `1..<N>` and invokes `flush_out ()` **before** executing any test body.
4. **Isolation & Exception Containment:**
   - Each test receives `{ seed = Prng.sub_seed opts.seed id; sabotage = opts.sabotage }`.
   - Runs inside `Safe.recoverable`: `Sys.Break` and `Out_of_memory` propagate; any other exception is caught, its constructor name (`Safe.exn_name`) may be logged to `err_out`, and the verdict becomes `Verdict.Fail { failure_id = "panic"; message = "the test panicked" }` without copying the exception payload or message into TAP.
   - Under `--sabotage always-pass`, `ctx_deep_equal` and `ctx_error_is` return `Verdict.Pass`, while `ctx.seed`, panic containment, hand-constructed failures, and the failure-ID boundary check remain active.
5. **Serialization Boundary & YAML Escaping:**
   - Before printing `not ok <n> - <id>` for a `Fail` verdict, `Harness.run` checks `Verdict.is_registered_failure_id failure_id`.
   - An unregistered ID immediately emits `Bail out! invalid failure id\n`, flushes, sets `summary.bailed = true`, retains prior `passed`/`failed` counts (without counting the malformed verdict), stops the suite, and yields exit code `1`, never printing the offending ID or message.
   - `failure_id` and `message` are formatted with `yaml_quote`, escaping `"`, `\`, `\n`, `\r`, `\t`, C0/DEL/C1 controls (`0x00..0x1F`, `0x7F..0x9F`), `U+2028`, `U+2029`, and `U+FEFF` as `\uXXXX`. Invalid UTF-8 bytes in untrusted strings are escaped as `\xHH` via `Escape.escape_text` / dedicated `yaml_quote`.
   - Any `Sys_error` raised when writing or flushing TAP output causes `run_main` to report an error on `stderr` and return exit code `1`.

---

## 7. Level 1 Matchers API (`Expect`)

`Expect.expect actual` wraps an actual value in `'a expectation`, supporting `not_` negation and raising `Expect.Assertion_error { message; operator }` on failure:

- Identity / bit-exact equality: `to_be` (`?eq`), `to_be_phys`, `to_be_f64`
- Deep & strict structural equality: `to_equal` (`('a -> Tfv.value)`), `to_equal_tfv`, `to_strict_equal`
- Booleans & option / result states: `to_be_true`, `to_be_false`, `to_be_truthy`, `to_be_falsy`, `to_be_null` (`'a option`), `to_be_none`, `to_be_some`, `to_be_ok`, `to_be_error`
- Floating-point: `to_be_nan`, `to_be_close_to` (`?precision:int`, default `2`, `abs_float (actual -. expected) < (10.0 ** float_of_int (-precision)) /. 2.0`, rejecting NaN)
- Ordering: `to_be_greater_than`, `to_be_greater_than_or_equal`, `to_be_less_than`, `to_be_less_than_or_equal` (for `int`, `int64`, `float` with NaN rejection, `Bigint.t`, `string`, or custom `~cmp`)
- Containment & length: `to_contain_substring`, `to_contain` (`?eq`), `to_contain_tfv`, `to_have_length` (`('a -> int)`), `to_have_string_length`, `to_have_list_length`
- Exceptions: `to_throw` (`?substring`), `to_throw_matching` (`exn -> bool`), re-raising `Sys.Break` and `Out_of_memory`.

---

## 8. Self-Corpus & Negative Control (`Self_corpus`, `bin/self_corpus_runner.ml`)

`Self_corpus.build_suite : Tfv.record list -> Harness.suite` registers each record in `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (85 cases) covering all 8 `op`s: `deep_equal`, `error_is`, `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`, and `tfv_reject`. Missing or ill-typed fields fail with `corpus-malformed`; mismatched results fail with `corpus-mismatch`.

`bin/self_corpus_runner.ml` parses CLI arguments (`Harness.parse_args`), locates `code/specs/fixtures/test-bootstrap-v1/cases.tfv` by walking up from `Sys.getcwd ()`, reads and parses it with `Tfv.parse_file`, builds the suite via `Self_corpus.build_suite`, and exits with `Harness.run_main`.

`BUILD` and `BUILD_windows` both declare `# needs-toolchain: python` on line 1 and execute:

1. `opam install . --deps-only --with-test --with-dev-setup -y`
2. `opam exec -- dune build @fmt`
3. `opam exec -- dune build bin/self_corpus_runner.exe`
4. Direct execution of `_build/default/bin/self_corpus_runner.exe` (0 exit, 85/85 `ok`)
5. `python[3] ../../../scripts/warrant_negctl.py -- ./_build/default/bin/self_corpus_runner.exe --sabotage always-pass` (Windows uses `_build/default/bin/self_corpus_runner.exe`)
6. `python[3] ../../../scripts/bootstrap_harness_conformance.py`
7. `dune runtest --force --instrument-with bisect_ppx` and `bisect-ppx-report summary --per-file --expect ...`

---

## 9. Conformance, Verification, and Build-Tool Registration

1. **Unit & Contract Suites (`dune runtest`):**
   - All 64 existing VER05q Alcotest suites continue passing unchanged.
   - TFV AST parser/encoder conformance and every TF01 §8.1 rejection vector (BOM, CRLF, CR in comments vs records, strict UTF-8 overlongs/surrogates/out-of-range, 1000 vs 1001 digits, depth 64 vs 65, duplicate NaN map keys, canonical byte-for-byte round-trip).
   - `Verdict` core, IEEE-754 float64 canonicalization, and 15-ID vocabulary checks.
   - `Harness` contracts: CLI argument validation, deterministic byte-order sorting and shuffling, sub-seed isolation, exception containment without message leak, YAML escaping across `U+0000..U+2FFF`, invalid/duplicate test ID bail-out, invalid failure ID bail-out at serialization boundary, and failing output-sink handling.
   - Full `Expect` matcher & `not_` test suite.
   - 85-case `Self_corpus` replay and `--sabotage always-pass` verification.
2. **Coverage & Capability Gates:**
   - `bisect_ppx` coverage report covering every `.ml` module in `src/` (>95% coverage).
   - `ocaml/ca-capability-analyzer` passes cleanly against `required_capabilities.json`.
3. **Build-Tool Registration:**
   - `ocaml/test-bootstrap` is registered in `code/programs/go/build-tool/repository_inputs.go` under `isTestBootstrapInput` / `testBootstrapPaths` so changes to `code/specs/fixtures/test-bootstrap-v1/`, `code/scripts/tfv.py`, or `code/scripts/bootstrap_harness_conformance.py` select `ocaml/test-bootstrap`.
