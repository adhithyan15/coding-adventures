/// Fuzz campaign for `coding_adventures_rsa_pss_algorithm_policy`,
/// using the in-lane `fuzz` package: hostile bytes frame
/// profiles, ceilings, and candidates, and the model asserts
/// policy construction and validation only ever throw the lane
/// errors, stay deterministic, and keep accepted evidence
/// consistent. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_rsa_pss_algorithm_policy/rsa_pss_algorithm_policy.dart';
import 'package:test/test.dart';

const _digests = [
  RsaPssDigestAlgorithm.sha256,
  RsaPssDigestAlgorithm.sha384,
  RsaPssDigestAlgorithm.sha512,
];

RsaPssAlgorithmProfile _profile(int m, int g, int s) =>
    RsaPssAlgorithmProfile(_digests[m % 3], _digests[g % 3], s);

Object _run(Uint8List input) {
  if (input.length < 8) {
    return const RsaPssAlgorithmPolicyError(EmptyAllowedProfiles());
  }
  final profiles = [
    _profile(input[0], input[1], input[2]),
    _profile(input[3], input[4], input[5]),
  ];
  try {
    final policy = RsaPssAlgorithmPolicy(profiles, input[6]);
    final candidate = RsaPssAlgorithmParameters(
      _digests[input[0] % 3],
      _digests[input[1] % 3],
      input[2],
      input[7],
    );
    return validateRsaPssAlgorithmParameters(candidate, policy);
  } on RsaPssAlgorithmPolicyError catch (e) {
    return e;
  } on RsaPssAlgorithmValidationError catch (e) {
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
    cov.recordEdge(a is ValidatedRsaPssAlgorithmProfile ? 80 : 81);
    final b = _run(input);
    if (a is ValidatedRsaPssAlgorithmProfile &&
        b is ValidatedRsaPssAlgorithmProfile) {
      if (a.profile != b.profile) {
        return OutcomeCrash('flaky-validate', ['determinism']);
      }
    } else if (a != b) {
      return OutcomeCrash('flaky-validate', ['determinism']);
    }
    if (a is ValidatedRsaPssAlgorithmProfile) {
      // Accepted evidence echoes a coherent profile.
      if (a.saltLength < 0) {
        return OutcomeCrash('bad-evidence', ['decode']);
      }
    } else if (a is RsaPssAlgorithmPolicyError ||
        a is RsaPssAlgorithmValidationError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on RsaPssAlgorithmPolicyError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } on RsaPssAlgorithmValidationError {
    // Unreachable: _run catches every validation error too.
    return OutcomeCrash('validation-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0, 0, 32, 1, 1, 48, 64, 1]),
      Uint8List.fromList([2, 2, 64, 2, 2, 64, 64, 1]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0x01)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 709); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(709)),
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
