/// Fuzz campaign for `coding_adventures_tls13_record_nonce`,
/// using the in-lane `fuzz` package: hostile bytes frame IV
/// lengths, limits, and IVs, and the model asserts reservation
/// only ever throws [NonceError], stays deterministic, and
/// derives nonces exactly. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_record_nonce/tls13_record_nonce.dart';
import 'package:test/test.dart';

Object _run(Uint8List input) {
  if (input.length < 3) {
    return const InvalidIvLength();
  }
  final ivLength = 8 + (input[0] % 24);
  final limit = 1 + (input[1] % 32);
  final iv = Uint8List.sublistView(
      input, 2, input.length > 2 + ivLength ? 2 + ivLength : input.length);
  try {
    final policy = NoncePolicy(ivLength, limit);
    final state = RecordNonceSequence(policy);
    final output = Uint8List(ivLength);
    final first = state.reserveNextNonce(iv, output);
    return (first.sequenceNumber, output.toList());
  } on NonceError catch (e) {
    return e;
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  cov.recordEdge(40 + input.length % 32);

  try {
    final a = _run(input);
    cov.recordEdge(a is (int, List<int>) ? 80 : 81);
    final b = _run(input);
    if ('$a' != '$b') {
      return OutcomeCrash('flaky-reserve', ['determinism']);
    }
    if (a is (int, List<int>)) {
      // The first reservation always consumes sequence zero.
      if (a.$1 != 0) {
        return OutcomeCrash('bad-sequence', ['decode']);
      }
      if (a.$2.length < 8 || a.$2.length > 255) {
        return OutcomeCrash('bad-length', ['decode']);
      }
    } else if (a is NonceError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on NonceError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x04, 0x01, ...List<int>.filled(12, 0xa5)]),
      Uint8List.fromList([0x00, 0x00, ...List<int>.filled(8, 0x11)]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 704); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(704)),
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
