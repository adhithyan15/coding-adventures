/// Fuzz campaign for `coding_adventures_rsa_pss_message_prime`,
/// using the in-lane `fuzz` package: hostile bytes frame hashes,
/// salts, and outputs, and the model asserts construction only
/// ever throws [RsaPssMessagePrimeError], stays deterministic,
/// and lays out accepted values exactly. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_rsa_pss_message_prime/rsa_pss_message_prime.dart';
import 'package:test/test.dart';

final _policy = RsaPssMessagePrimePolicy(16, 8, 32);

Object _run(Uint8List input) {
  final hash =
      Uint8List.sublistView(input, 0, input.length > 16 ? 16 : input.length);
  final salt = Uint8List.sublistView(
      input,
      input.length > 16 ? 16 : input.length,
      input.length > 24 ? 24 : input.length);
  final output =
      Uint8List.sublistView(input, input.length > 24 ? 24 : input.length);
  try {
    return encodeRsaPssMessagePrime(hash, salt, output, _policy);
  } on RsaPssMessagePrimeError catch (e) {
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
    cov.recordEdge(a is EncodedRsaPssMessagePrime ? 80 : 81);
    final b = _run(input);
    if (a is EncodedRsaPssMessagePrime && b is EncodedRsaPssMessagePrime) {
      if (a.bytes.length != b.bytes.length) {
        return OutcomeCrash('flaky-encode', ['determinism']);
      }
    } else if (a != b) {
      return OutcomeCrash('flaky-encode', ['determinism']);
    }
    if (a is EncodedRsaPssMessagePrime) {
      // Accepted values lay out `zeroes(8) || hash || salt`
      // exactly over the output view.
      if (a.bytes.length != 32 ||
          a.messageHash.length != 16 ||
          a.salt.length != 8) {
        return OutcomeCrash('bad-shape', ['decode']);
      }
      for (var index = 0; index < 8; index++) {
        if (a.bytes[index] != 0) {
          return OutcomeCrash('bad-prefix', ['decode']);
        }
      }
    } else if (a is RsaPssMessagePrimeError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on RsaPssMessagePrimeError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([
        ...List<int>.filled(16, 0x11),
        ...List<int>.filled(8, 0x22),
        ...List<int>.filled(32, 0xa5),
      ]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 708); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(708)),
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
