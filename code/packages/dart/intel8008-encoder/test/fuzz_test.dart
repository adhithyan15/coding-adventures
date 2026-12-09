/// Fuzz campaign for `coding_adventures_intel8008_encoder`,
/// using the in-lane `fuzz` package: hostile bytes feed
/// immediates and addresses, and the model asserts totality
/// (encoding never throws), determinism, u8 bytes, and address
/// round-trips. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_intel8008_encoder/intel8008_encoder.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

bool _listsEqual(List<int> a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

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
    var n = b() | (b() << 8);
    if (b() % 2 == 0) {
      n |= b() << 16;
    }
    if (b() % 5 == 0) {
      n -= 70000;
    }
    cov.recordEdge(40 + j % 32);

    final mvi = encodeMviA(n);
    final jm = encodeJmp(n);
    final ca = encodeCal(n);
    cov.recordEdge(80 + (mvi[1] ^ jm[1] ^ ca[2]) % 64);
    if (!_listsEqual(encodeMviA(n), mvi) ||
        !_listsEqual(encodeJmp(n), jm) ||
        !_listsEqual(encodeCal(n), ca)) {
      return OutcomeCrash('nondeterministic', ['encode']);
    }
    for (final byte in [...mvi, ...jm, ...ca]) {
      if (byte < 0 || byte >= 256) {
        return OutcomeCrash('out-of-range', ['u8']);
      }
    }
    // Address round-trip through the masked value.
    final masked = n & 0x3FFF;
    if (jm[1] | (jm[2] << 8) != masked || ca[1] | (ca[2] << 8) != masked) {
      return OutcomeCrash('field-loss', ['addr']);
    }
    if (mvi[1] != n & 0xFF) {
      return OutcomeCrash('field-loss', ['mvi']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 664); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(664)),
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
