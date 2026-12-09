/// Fuzz campaign for `coding_adventures_rsa_pss_hash_match`,
/// using the in-lane `fuzz` package: hostile bytes choose
/// policies and hash pairs, and the model asserts validation
/// only ever throws [RsaPssHashMatchError], stays deterministic,
/// and accepts exactly the equal pairs. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_rsa_pss_hash_match/rsa_pss_hash_match.dart';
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
    final length = 1 + b() % 64;
    final ceiling = b() % 3 == 0 ? length : length + b() % 64;
    final computed = Uint8List.fromList([for (var i = 0; i < length; i++) b()]);
    final encoded = Uint8List.fromList(computed);
    // Corrupt 0..2 bytes (sometimes none).
    for (var i = 0; i < b() % 3; i++) {
      encoded[b() % length] ^= 1 << (b() % 8);
    }
    // Sometimes truncate one side to force length errors.
    final cutComputed = b() % 5 == 0;
    final cutEncoded = b() % 5 == 1;
    final c = cutComputed
        ? Uint8List.fromList(computed.sublist(0, b() % length))
        : computed;
    final e = cutEncoded
        ? Uint8List.fromList(encoded.sublist(0, b() % (length + 1)))
        : encoded;
    cov.recordEdge(40 + (c.length + e.length) % 64);

    Object run() {
      try {
        final matched = validateRsaPssHashMatch(
            c, e, RsaPssHashMatchPolicy(length, ceiling));
        return 'OK ${matched.hashLength}';
      } on RsaPssHashMatchError catch (error) {
        return error;
      }
    }

    final a = run();
    cov.recordEdge(a is String ? 80 : 81);
    if (run() != a) {
      return OutcomeCrash('flaky-validate', ['determinism']);
    }
    // Oracle: acceptance iff both lengths match and bytes equal.
    var equal = c.length == length && e.length == length;
    if (equal) {
      for (var i = 0; i < length; i++) {
        if (c[i] != e[i]) {
          equal = false;
          break;
        }
      }
    }
    if (equal && a is! String) {
      return OutcomeCrash('false-reject', ['oracle']);
    }
    if (!equal && a is String) {
      return OutcomeCrash('false-accept', ['oracle']);
    }
    return const OutcomePass();
  } on RsaPssHashMatchError {
    // Unreachable: run() catches every lane error. Any escape is
    // a real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.generate(32, (i) => i)),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 675); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(675)),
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
