/// Fuzz campaign for
/// `coding_adventures_tls13_compatibility_change_cipher_spec`,
/// using the in-lane `fuzz` package: hostile bytes frame
/// compatibility bodies, and the model asserts decoding only
/// ever throws [CompatibilityChangeCipherSpecError], stays
/// deterministic, and re-encodes the canonical body exactly.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_compatibility_change_cipher_spec/tls13_compatibility_change_cipher_spec.dart';
import 'package:test/test.dart';

Object _run(Uint8List input) {
  try {
    return decodeCompatibilityChangeCipherSpec(input);
  } on CompatibilityChangeCipherSpecError catch (e) {
    return e;
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    // Empty still decodes (to an error); record and continue.
  }
  cov.recordEdge(input.isEmpty ? 0 : input[0] % 32);
  cov.recordEdge(40 + input.length % 32);

  try {
    final a = _run(input);
    cov.recordEdge(a is CompatibilityChangeCipherSpec ? 80 : 81);
    final b = _run(input);
    if (a != b) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a is CompatibilityChangeCipherSpec) {
      // The canonical body re-encodes to its exact input byte.
      final output = Uint8List(2);
      final written = encodeCompatibilityChangeCipherSpec(a, output);
      if (written != 1 || output[0] != 1 || output[1] != 0) {
        return OutcomeCrash('bad-encode', ['decode']);
      }
      try {
        encodeCompatibilityChangeCipherSpec(a, Uint8List(0));
        return OutcomeCrash('short-accepted', ['decode']);
      } on CompatibilityChangeCipherSpecError catch (e) {
        if (e.kind is! OutputTooSmall) {
          return OutcomeCrash('bad-short-error', ['decode']);
        }
      }
    } else if (a is CompatibilityChangeCipherSpecError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on CompatibilityChangeCipherSpecError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([1]),
      Uint8List.fromList([0]),
      Uint8List.fromList([1, 0]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 706); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(706)),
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
