/// Fuzz campaign for `coding_adventures_tls13_cookie`,
/// using the in-lane `fuzz` package: hostile bytes frame cookie
/// extension data, and the model asserts decoding only ever
/// throws [CookieError], stays deterministic, re-encodes
/// accepted cookies exactly, and binds echoes soundly. Fixed
/// seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_cookie/tls13_cookie.dart';
import 'package:test/test.dart';

final _limits = CookieLimits(64);

Object _run(Uint8List input) {
  try {
    return decodeCookie(input, _limits);
  } on CookieError catch (e) {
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
    cov.recordEdge(a is Tls13Cookie ? 80 : 81);
    final b = _run(input);
    if (a != b) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a is Tls13Cookie) {
      // Accepted cookies re-encode to their exact extension
      // data, bind to themselves, and reject a flipped echo.
      final output = Uint8List(a.length + 2);
      final reencoded = encodeCookie(a.cookie, _limits, output);
      if (reencoded != a) {
        return OutcomeCrash('bad-reencode', ['decode']);
      }
      final echoed = bindCookieEcho(a, a);
      if (echoed.helloRetryRequest != a || echoed.clientHello != a) {
        return OutcomeCrash('bad-echo', ['decode']);
      }
      if (a.length >= 1) {
        final flipped = Uint8List.fromList(a.extensionData);
        flipped[2] ^= 0x01;
        final other = _run(flipped);
        if (other is Tls13Cookie) {
          try {
            bindCookieEcho(a, other);
            return OutcomeCrash('flipped-accepted', ['decode']);
          } on EchoMismatch {
            // Expected.
          }
        }
      }
    } else if (a is CookieError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on CookieError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x00, 0x04, 0xde, 0xad, 0xbe, 0xef]),
      Uint8List.fromList([0x00, 0x01, 0x00]),
      Uint8List.fromList([0x00, 0x00]),
      Uint8List.fromList([0x00]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 695); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(695)),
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
