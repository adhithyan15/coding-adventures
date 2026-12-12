## [0.01] - L0 Bootstrap Harness & L1 Matchers (TF01q)

### Added

- Implemented TFV v1 typed AST (`Tfv::Null`, `Bool`, `Int`, `F64`, `Bytes`, `Text`,
  `List`, `Map`, `Record`, `Error`), `parse_file`, and byte-exact canonical encoder
  (`encode_value`, `encode_record`, `encode_file`) in `Tfv.pm`.
- Added `bounded_strict` and `shuffle_order` to `Prng.pm` for TF01 deterministic
  UTF-8 byte-ordered Fisher-Yates test execution.
- Added `Verdict.pm` implementing the closed 15-ID failure vocabulary
  (`is_registered_failure_id`), canonical IEEE-754 big-endian f64 bit operations via
  `pack('d>', ...)` / `unpack('Q>', ...)`, `values_equal`, `deep_equal`, `error_is`,
  and `to_value`.
- Added `Harness.pm` (`LANE = 'perl'`, `Suite`, `Ctx`, `Options`, `Outcome`, `Summary`,
  `parse_args`, `run_main`, `yaml_quote`) with `Safe::call` / `eval {}` panic/die/escape
  containment, upfront flushed `1..N`, and serialization-boundary `Bail out! invalid failure id`.
- Added Level 1 `Expect.pm` (`expect($actual)` with `not` negation and `AssertionError`).
- Added `SelfCorpus.pm` and standalone `bin/self_corpus_runner.pl` replaying all 85 cases
  in `code/specs/fixtures/test-bootstrap-v1/cases.tfv` with `--seed` and
  `--sabotage always-pass` verified by `code/scripts/warrant_negctl.py`.
- Added `t/16-tfv-ast.t`, `t/17-verdict.t`, `t/18-harness.t`, `t/19-expect.t`, and
  `t/20-self-corpus.t`; updated `BUILD`, `BUILD_windows` (`# needs-toolchain: python`,
  `-Ilib`, no `PERL5LIB`), `README.md`, and `build-tool` repository input registration.
