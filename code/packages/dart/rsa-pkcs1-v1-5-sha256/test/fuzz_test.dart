/// Fuzz campaign for `coding_adventures_rsa_pkcs1_v1_5_sha256`,
/// using the in-lane `fuzz` package: hostile bytes build encoded
/// messages and digests, and the model asserts validation only
/// ever throws [Sha256EncodedMessageError], stays deterministic,
/// and accepts exactly the canonical messages. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_rsa_pkcs1_v1_5_sha256/rsa_pkcs1_v1_5_sha256.dart';
import 'package:test/test.dart';

import 'mirror_test.dart' show digestInfoPrefix;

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
    // Mostly canonical-shaped with mutations, sometimes noise.
    Uint8List encoded;
    Uint8List digest;
    if (b() % 100 < 70) {
      final padding = 8 + b() % 120;
      digest = Uint8List.fromList([for (var i = 0; i < 32; i++) b()]);
      final bytes = [
        0x00,
        0x01,
        for (var i = 0; i < padding; i++) 0xff,
        0x00,
        ...digestInfoPrefix,
        ...digest,
      ];
      // 0..3 mutations.
      for (var i = 0, n = b() % 4; i < n; i++) {
        bytes[b() % bytes.length] ^= 1 << (b() % 8);
      }
      encoded = Uint8List.fromList(bytes);
      // Sometimes the expected digest differs from the embedded one.
      if (b() % 3 == 0) {
        digest = Uint8List.fromList(digest);
        digest[b() % 32] ^= 0x01;
      }
    } else {
      encoded =
          Uint8List.fromList([for (var i = 0, n = b() % 200; i < n; i++) b()]);
      digest = Uint8List.fromList([for (var i = 0; i < 32; i++) b()]);
    }
    cov.recordEdge(40 + encoded.length % 96);

    Object run() {
      try {
        return validateSha256EncodedMessage(encoded, digest);
      } on Sha256EncodedMessageError catch (e) {
        return e;
      }
    }

    final a = run();
    cov.recordEdge(a is ValidatedSha256EncodedMessage ? 80 : 81);
    if (run() != a) {
      return OutcomeCrash('flaky-validate', ['determinism']);
    }
    if (a is ValidatedSha256EncodedMessage) {
      // Accepted: re-verify the shape independently.
      if (encoded.length < minimumEncodedMessageLength ||
          encoded[0] != 0x00 ||
          encoded[1] != 0x01) {
        return OutcomeCrash('bad-accept', ['oracle']);
      }
      final diStart = encoded.length - sha256DigestInfoLength;
      for (var i = 2; i < diStart - 1; i++) {
        if (encoded[i] != 0xff) {
          return OutcomeCrash('bad-accept-padding', ['oracle']);
        }
      }
      if (encoded[diStart - 1] != 0x00) {
        return OutcomeCrash('bad-accept-separator', ['oracle']);
      }
      for (var i = 0; i < digestInfoPrefix.length; i++) {
        if (encoded[diStart + i] != digestInfoPrefix[i]) {
          return OutcomeCrash('bad-accept-prefix', ['oracle']);
        }
      }
      for (var i = 0; i < sha256DigestLength; i++) {
        if (encoded[diStart + digestInfoPrefix.length + i] != digest[i]) {
          return OutcomeCrash('bad-accept-digest', ['oracle']);
        }
      }
    }
    return const OutcomePass();
  } on Sha256EncodedMessageError {
    // Unreachable: run() catches every lane error. Any escape is
    // a real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.filled(94, 0xff)),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(96, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 678); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 128,
          seed: seed ?? BigInt.from(679)),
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
