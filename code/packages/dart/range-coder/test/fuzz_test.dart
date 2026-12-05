/// Hostile-input fuzz campaign for the range-coder lane over the
/// in-lane `fuzz` package: hostile (bit, prob) scripts (including
/// out-of-range probs) and hostile decoder bytes (short, huge-state,
/// truncated). Encoding must throw only [RangeError]; decoding must
/// never throw; valid round-trips must be exact and deterministic.
/// Fixed seed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_range_coder/range_coder.dart';
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  var cursor = 0;
  int next() => cursor < input.length ? input[cursor++] : 0;

  try {
    // Hostile encode script.
    final script = <(bool, int)>[];
    final scriptLen = next() % 40;
    for (var i = 0; i < scriptLen; i++) {
      final bit = next().isEven;
      // Mostly valid probs, sometimes hostile.
      final prob = next() % 8 == 0 ? next() - 100 : next();
      script.add((bit, prob));
    }

    Uint8List? bytes;
    try {
      final enc = BoolEncoder();
      for (final entry in script) {
        enc.writeBit(entry.$1, entry.$2);
      }
      bytes = enc.finish();
    } on RangeError {
      return const OutcomePass();
    }
    cov.recordEdge(bytes.length % 64);

    // Hostile truncation (possibly below the seed).
    final cut = next() % (bytes.length + 3);
    final hostile = bytes.sublist(0, bytes.length - cut.clamp(0, bytes.length));
    final dec = BoolDecoder(hostile);
    final got = <bool>[];
    for (var i = 0; i < script.length; i++) {
      got.add(dec.readBit(script[i].$2));
    }
    if (cut == 0) {
      for (var i = 0; i < script.length; i++) {
        if (got[i] != script[i].$1) {
          return const OutcomeCrash('model-divergence', ['round-trip']);
        }
      }
    }

    // writeBits/readBits with hostile n/values.
    try {
      final enc2 = BoolEncoder();
      enc2.writeBits(next() * 1000003, next() - 50);
      final dec2 = BoolDecoder(enc2.finish());
      dec2.readBits(next() - 50);
    } on RangeError {
      // Fail-closed domain errors are fine.
    }

    // Determinism: re-encode and compare bytes.
    final enc3 = BoolEncoder();
    for (final entry in script) {
      enc3.writeBit(entry.$1, entry.$2);
    }
    final bytes3 = enc3.finish();
    if (bytes3.length != bytes.length) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    for (var i = 0; i < bytes.length; i++) {
      if (bytes3[i] != bytes[i]) {
        return const OutcomeCrash('model-divergence', ['nondeterministic']);
      }
    }
    return const OutcomePass();
  } catch (_) {
    // Domain errors are caught above; anything else is a
    // fail-closed violation.
    return const OutcomeCrash('unexpected-throw', ['coder']);
  }
}

void main() {
  test('fuzz hostile scripts and streams', () {
    final corpus = <Uint8List>[
      Uint8List.fromList([10, 1, 128, 0, 200, 1, 64]),
      Uint8List.fromList([255, 255, 255]),
      Uint8List.fromList([0]),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(
          maxIterations: 3000, seed: BigInt.from(1818), maxInputLen: 64),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(3000));
  });
}
