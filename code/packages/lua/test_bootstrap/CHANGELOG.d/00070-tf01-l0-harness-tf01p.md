## 0.3.0 (TF01p)

- Implemented full TF01 Level 0 bootstrap harness conformance for Lua 5.4 (`code/specs/TF01p-lua-test-bootstrap.md`) with zero third-party runtime dependencies and 100% backward compatibility with all existing `VER05o` PBT and `VER06p` fuzz exports.
- Extended `tfv.lua` with typed `Tfv.Value` AST constructors, strict `Tfv.parse_file`, canonical `Tfv.encode` / `Tfv.encode_record` / `Tfv.encode_file`, IEEE-754 float64 bit helpers (`string.pack(">d", x)` / `string.unpack(">I8", ...)`), `Tfv.canonical_f64`, `Tfv.values_equal`, 64-level nesting limit, 1,000-digit canonical decimal integer support, strict UTF-8 validation, and duplicate NaN map-key rejection.
- Extended `prng.lua` with `Prng.shuffle_order(seed, ids)` (UTF-8 byte-order sort via `Canon.byte_less` followed by SplitMix64 Fisher-Yates).
- Added `verdict.lua` with the closed 15-ID failure vocabulary (`L0_FAILURE_IDS`, `REGISTERED_FAILURE_IDS`, `is_registered_failure_id`, mirrored on `failure_ids.lua` without changing `FailureIds.ALL` / `FailureIds.is_failure_id`) and pure `deep_equal` / `error_is`.
- Added `harness.lua` with `Suite`, `Ctx`, `parse_args`, `run_main`, upfront flushed `1..N` TAP v14 output, `pcall` panic containment without leaking error payloads, serialization-boundary `Bail out! invalid failure id`, and YAML double-quoted escaping.
- Added Level 1 `expect.lua` assertion helpers (`Expect.expect` with `.is_not`/`.never`, IEEE-754 bit identity, deep equality, numeric/collection/error matchers).
- Added `self_corpus.lua` and standalone CLI `bin/self_corpus_runner.lua` replaying all 85 `code/specs/fixtures/test-bootstrap-v1/cases.tfv` cases with `--seed` and `--sabotage always-pass` verified by `warrant_negctl.py`.
- Added `test_tf01_tfv.lua`, `test_tf01_l0_contracts.lua`, and `test_tf01_expect.lua`, updated rockspec, `README.md`, `BUILD`, `BUILD_windows`, and registered `lua/test_bootstrap` as a `test-bootstrap-v1` consumer in `go/build-tool`.
