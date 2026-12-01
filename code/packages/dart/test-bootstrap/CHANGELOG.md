# Changelog

## 0.1.0

- Initial Dart lane of TF01 (`TF01e-dart-test-bootstrap.md`), completing
  `test-bootstrap` package presence across all 18 host languages.
- Implemented TFV v1 typed AST, strict parser (`parseTfvFile`), and canonical
  encoder (`encodeTfvRecord`, `encodeTfvFile`) with 64-level nesting bounds,
  1,000-digit `BigInt` validation, and strict UTF-8 decoding.
- Implemented bit-exact IEEE-754 float64 comparison (`canonicalF64`,
  `doubleToF64Bits`, `f64BitsToDouble`), `valuesEqual`, `deepEqual`, `errorIs`,
  and `toValue`.
- Reused `SplitMix64` and `fnv1a64` from `coding_adventures_pbt` (`../pbt`)
  with zero third-party runtime dependencies; added `boundedStrict`, TF01
  `subSeed`, and UTF-8 byte-ordered `shuffleOrder`.
- Implemented closed 15-ID failure vocabulary enforced at the TAP v14
  serialization boundary, `Suite`/`Ctx`/`runMain`, YAML scalar escaping, and
  panic containment.
- Added Level 1 `expect(...)` matchers and `.not` negation.
- Added standalone `bin/self_corpus_runner.dart` replaying all 85 cases of
  `code/specs/fixtures/test-bootstrap-v1/cases.tfv` with `--sabotage always-pass`
  verified by `code/scripts/warrant_negctl.py`.
