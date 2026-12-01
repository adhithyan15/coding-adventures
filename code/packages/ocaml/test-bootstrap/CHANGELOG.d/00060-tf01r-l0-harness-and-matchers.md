## 0.2.0 (TF01r Level 0 Bootstrap Harness & Level 1 Matchers)

- Implemented the TF01 Level 0 bootstrap harness (`TF01r`) with zero external opam runtime
  dependencies beyond the OCaml 5.2.1 standard library while keeping all existing VER05q PBT
  modules, exports, and 64 Alcotest suites intact.
- Added `Prng.bounded_strict` and `Prng.shuffle_order` (UTF-8 byte-order sort via
  `String.compare` followed by SplitMix64 Fisher-Yates).
- Extended `Tfv` with the typed AST (`Tfv.value`, `Tfv.record`), strict parser (`Tfv.parse_file`),
  canonical encoder (`Tfv.encode_value`, `Tfv.encode_record`, `Tfv.encode_file`), IEEE-754 float64
  bit helpers (`canonical_f64`, `f64_bits_of_float`, `float_of_f64_bits`, `f64_equal`), and
  bit-exact `Tfv.values_equal`.
- Added `Verdict` (closed 15-ID failure vocabulary across L0, L2 PBT, and L3 Fuzz; `deep_equal`;
  `error_is`), `Harness` (`lane = "ocaml"`, CLI `--seed`/`--sabotage always-pass`/`--nocapture`,
  upfront flushed `1..N` TAP v14 output, exception containment without message leaks, YAML
  double-quoted escaping, serialization-boundary `Bail out! invalid failure id`), `Expect` (Level 1
  assertions with `not_` negation), `Self_corpus`, and standalone `bin/self_corpus_runner.ml`.
- Added `test/test_tf01.ml` covering TFV AST/round-trip/rejections, L0 contracts, CLI/I/O exits,
  negative controls, `Expect` matchers, and 85-case `test-bootstrap-v1` replay + sabotage
  (71/71 Alcotest suites passing; 97.58% overall `bisect_ppx` coverage).
- Updated `BUILD`, `BUILD_windows`, `required_capabilities.json`, and registered
  `ocaml/test-bootstrap` in `code/programs/go/build-tool/repository_inputs.go`.
