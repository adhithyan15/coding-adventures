/// Fuzz campaign for
/// `coding_adventures_tls13_signature_scheme_policy`, using the
/// in-lane `fuzz` package: hostile bytes build wire ids and
/// allowlists, and the model asserts only-[PolicyError]
/// totality, determinism, and selection soundness. Fixed seed,
/// so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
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
    final wireId = b() | (b() << 8);
    final allowed = [
      for (var i = 0, n = b() % 5; i < n; i++) SignatureScheme.values[b() % 3]
    ];
    cov.recordEdge(40 + (wireId + allowed.length) % 64);

    Object run() {
      try {
        final policy = SignatureSchemePolicy(allowed);
        return policy.select(wireId);
      } on PolicyError catch (e) {
        return e;
      }
    }

    final a = run();
    cov.recordEdge(a is AuthorizedSignatureScheme ? 80 : 81);
    if (run() != a) {
      return OutcomeCrash('flaky-select', ['determinism']);
    }
    if (a is AuthorizedSignatureScheme) {
      // Soundness: the authorized scheme is allowed and its id
      // is the queried one; parameters bind the scheme's hash.
      if (!allowed.contains(a.scheme) || a.scheme.wireId != wireId) {
        return OutcomeCrash('unsound-select', ['policy']);
      }
      final params = a.parameters;
      if (params.scheme != a.scheme ||
          params.messageHash != params.mgf1Hash ||
          params.saltLength != params.messageHash.outputLength ||
          params.publicKeyAlgorithm != PublicKeyAlgorithm.rsaEncryption) {
        return OutcomeCrash('unbound-params', ['policy']);
      }
    }
    return const OutcomePass();
  } on PolicyError {
    // Unreachable: run() catches every lane error. Any escape is
    // a real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x04, 0x08]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 682); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(682)),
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
