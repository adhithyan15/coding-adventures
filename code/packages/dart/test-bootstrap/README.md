# coding_adventures_test_bootstrap (Dart)

Level 0 bootstrap test harness, TFV v1 parser/encoder, deterministic
SplitMix64 run protocol, TAP v14 reporter, and Level 1 `expect(...)` matchers:
the Dart lane of [TF01e](../../../specs/TF01e-dart-test-bootstrap.md).

This package sits at the bottom of the Dart verification stack alongside
[`coding_adventures_pbt`](../pbt/README.md), importing `SplitMix64` and
`fnv1a64` from `../pbt` with zero third-party runtime dependencies.

## Features

- **TFV v1 Codec:** Strict line-oriented parser (`parseTfvFile`) and canonical
  encoder (`encodeTfvRecord`, `encodeTfvFile`) supporting 64-level nesting
  bounds, arbitrary-precision `BigInt` integers up to 1,000 digits, raw
  IEEE-754 float64 bit patterns, strict UTF-8 validation, and duplicate-key
  rejection.
- **Bit-Exact Deep Equality (`deepEqual` / `valuesEqual`):** Canonicalizes NaN
  payloads (`0x7ff8000000000000`), keeps `-0.0` distinct from `+0.0`, keeps
  `TfvBytes` distinct from `TfvText` and `TfvInt` distinct from `TfvF64`, and
  compares maps regardless of entry order.
- **Deterministic Run Protocol (`Suite`, `Ctx`, `runMain`):** Sorts test IDs
  by UTF-8 byte order, shuffles with `SplitMix64(runSeed)`, isolates each test
  with `subSeed(runSeed, id)`, catches escaping throws as `panic` without
  leaking exception messages into TAP, and emits TAP v14 with YAML
  double-quoted escaping.
- **Closed 15-ID Failure Vocabulary:** Enforced at the TAP serialization
  boundary (`isRegisteredFailureId`), bailing out cleanly if an unregistered
  ID is returned.
- **Sabotage Negative Control (`--sabotage always-pass`):** Overrides only
  `Ctx.deepEqual` and `Ctx.errorIs` to pass, allowing external verification via
  `code/scripts/warrant_negctl.py`.
- **Level 1 Matchers (`expect`):** Fluent assertions (`toBe`, `toEqual`,
  `toStrictEqual`, `toBeTruthy`, `toBeFalsy`, `toBeNull`, `toBeInstanceOf`,
  `toBeNaN`, ordering, `toBeCloseTo`, `toContain`, `toHaveLength`, `toThrow`,
  and `.not`).

## Usage

```dart
import 'dart:io';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('math/add', (ctx) {
      return ctx.deepEqual(
        TfvInt(BigInt.from(2 + 2)),
        TfvInt(BigInt.from(4)),
      );
    });
  exitCode = await runMain(suite, args);
}
```

## Verification

```bash
dart pub get
dart test
dart format --output=none --set-exit-if-changed lib bin test
dart analyze --fatal-infos
dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95
dart run bin/self_corpus_runner.dart
python3 ../../../scripts/warrant_negctl.py -- dart run bin/self_corpus_runner.dart --sabotage always-pass
```
