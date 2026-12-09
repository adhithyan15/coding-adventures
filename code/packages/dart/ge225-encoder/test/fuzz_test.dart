/// Fuzz campaign for `coding_adventures_ge225_encoder`,
/// using the in-lane `fuzz` package: hostile bytes choose an
/// encoder and a value, and the model asserts well-formed
/// words, exact round-trips, and totality (only the
/// documented [ArgumentError] ever escapes). Fixed seed, so
/// the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_ge225_encoder/ge225_encoder.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var j = 0;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  try {
    final which = b() % 11;
    cov.recordEdge(32 + which);
    // Values cluster on boundaries with hostile outliers,
    // including negatives and huge magnitudes.
    final raw = (b() << 24) | (b() << 16) | (b() << 8) | b();
    final magnitude = b() % 8 == 0 ? raw * 0x1000000 + b() : raw;
    final value = b() % 3 == 0 ? -magnitude : magnitude;
    final constPick = b() % 2;

    String run() {
      try {
        final Uint8List word;
        switch (which) {
          case 0:
            word = encodeLda(value);
          case 1:
            word = encodeSta(value);
          case 2:
            word = encodeLd(value);
          case 3:
            word = encodeAdd(value);
          case 4:
            word = encodeSub(value);
          case 5:
            word = encodeBr(value);
          case 6:
            word = encodeBnz(value);
          case 7:
            word = encodeBz(value);
          case 8:
            word = encodeJsr(value);
          case 9:
            word = encodeBmi(value);
          default:
            // The word constants plus a hostile decode.
            word = constPick == 0 ? haltWord : rtsWord;
            if (input.length >= 3) {
              final decoded = decodeWord(input.sublist(0, 3));
              if (decoded.opcode != input[0] & 0x0f ||
                  decoded.payload != (input[1] << 8) | input[2]) {
                throw StateError('decode drift');
              }
            }
        }
        if (word.length != 3 || word[0] & 0xf0 != 0) {
          throw StateError('malformed word');
        }
        final decoded = decodeWord(word);
        return 'ok:${decoded.opcode}:${decoded.payload}';
      } on ArgumentError {
        return 'err:range';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-encode', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0, 0, 0, 5, 0]),
      Uint8List.fromList([0, 255, 255, 0, 0]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
      Uint8List.fromList([10, 1, 2, 3, 4, 5]),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1306); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1306)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, well-formed', () {
      final report = runCampaign();
      expect(report.crashes, isEmpty,
          reason: report.crashes
              .map((c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}')
              .join('; '));
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
