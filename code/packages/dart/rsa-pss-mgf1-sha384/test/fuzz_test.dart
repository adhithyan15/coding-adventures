/// Fuzz campaign for `coding_adventures_rsa_pss_mgf1_sha384`,
/// using the in-lane `fuzz` package: hostile bytes choose seeds,
/// lengths, and ceilings, and the model asserts expansion only
/// ever throws [Mgf1Sha384Error], stays deterministic, keeps
/// policy failures atomic, and keeps shorter masks as prefixes.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_rsa_pss_mgf1_sha384/rsa_pss_mgf1_sha384.dart';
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
    final seed = Uint8List.fromList([for (var i = 0; i < 48; i++) b()]);
    final length = b() % 200;
    final ceiling = switch (b() % 5) {
      0 => 0,
      1 => length,
      2 => maximumMgf1MaskLength,
      3 => b() % 200,
      _ => length + b() % 50,
    };
    cov.recordEdge(40 + (length + ceiling) % 32);

    Object run() {
      try {
        final limits = Mgf1Sha384Limits(ceiling);
        final output = Uint8List(length);
        generateMgf1Sha384Mask(seed, output, limits);
        return output;
      } on Mgf1Sha384Error catch (e) {
        return e;
      } on Mgf1Sha384LimitsError catch (e) {
        return e;
      }
    }

    final a = run();
    cov.recordEdge(a is Uint8List ? 80 : 81);
    final c = run();
    if ('$a' != '$c') {
      return OutcomeCrash('flaky-expand', ['determinism']);
    }
    if (a is Uint8List) {
      // Prefix: the full expansion starts with every prefix.
      final full = Uint8List(200);
      generateMgf1Sha384Mask(
          seed, full, Mgf1Sha384Limits(maximumMgf1MaskLength));
      for (var i = 0; i < a.length; i++) {
        if (a[i] != full[i]) {
          return OutcomeCrash('prefix-drift', ['expansion']);
        }
      }
    } else {
      // Failures are atomic: a retry into a sentinel buffer that
      // fails must not touch it.
      final sentinel = Uint8List.fromList(List.filled(length, 0xa5));
      try {
        generateMgf1Sha384Mask(seed, sentinel, Mgf1Sha384Limits(ceiling));
      } on Mgf1Sha384Error catch (_) {
        for (var i = 0; i < length; i++) {
          if (sentinel[i] != 0xa5) {
            return OutcomeCrash('dirty-failure', ['atomicity']);
          }
        }
      } on Mgf1Sha384LimitsError catch (_) {
        for (var i = 0; i < length; i++) {
          if (sentinel[i] != 0xa5) {
            return OutcomeCrash('dirty-failure', ['atomicity']);
          }
        }
      }
    }
    return const OutcomePass();
  } on Mgf1Sha384Error {
    return OutcomeCrash('error-escape', ['plumbing']);
  } on Mgf1Sha384LimitsError {
    return OutcomeCrash('limits-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.generate(48, (i) => i)),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 669); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(669)),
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
