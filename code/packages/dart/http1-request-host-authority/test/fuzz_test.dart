/// Fuzz campaign for `coding_adventures_http1_request_host_authority`,
/// using the in-lane `fuzz` package: hostile bytes frame hosts
/// and ports, and the model asserts validation only ever throws
/// [Http1RequestHostAuthorityError], stays deterministic, and
/// encodes accepted authorities exactly. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_http1_request_host_authority/http1_request_host_authority.dart';
import 'package:test/test.dart';

final _limits = Http1RequestHostAuthorityLimits(253, 259);

Object _run(Uint8List input) {
  final port = input.length < 2 ? null : (input[0] << 8) | input[1];
  final host = Uint8List.sublistView(input, input.length < 2 ? 0 : 2);
  try {
    return validateHttp1RequestHostAuthority(host, port, _limits);
  } on Http1RequestHostAuthorityError catch (e) {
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
    cov.recordEdge(a is Http1RequestHostAuthority ? 80 : 81);
    final b = _run(input);
    // Values carry no `==` (like the reference, which derives no
    // `PartialEq` for them), so determinism compares field by field.
    final same =
        a is Http1RequestHostAuthority && b is Http1RequestHostAuthority
            ? a.encodedLength == b.encodedLength && a.toString() == b.toString()
            : a == b;
    if (!same) {
      return OutcomeCrash('flaky-validate', ['determinism']);
    }
    if (a is Http1RequestHostAuthority) {
      // Accepted authorities encode to lowercase plus an exact
      // `:port` suffix, and short outputs fail cleanly.
      final output = Uint8List(a.encodedLength);
      final encoded = encodeHttp1RequestHostAuthority(a, output);
      if (encoded.length != a.encodedLength) {
        return OutcomeCrash('bad-length', ['decode']);
      }
      for (var index = 0; index < a.host.length; index++) {
        final byte = a.host[index];
        final lower = byte >= 0x41 && byte <= 0x5a ? byte + 0x20 : byte;
        if (encoded[index] != lower) {
          return OutcomeCrash('bad-case', ['decode']);
        }
      }
      try {
        encodeHttp1RequestHostAuthority(a, Uint8List(a.encodedLength - 1));
        return OutcomeCrash('short-accepted', ['decode']);
      } on OutputTooSmall {
        // Expected.
      }
    } else if (a is Http1RequestHostAuthorityError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on Http1RequestHostAuthorityError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x01, 0xbb, ...'OAuth.Example'.codeUnits]),
      Uint8List.fromList([0x00, 0x00, ...'example.test'.codeUnits]),
      Uint8List.fromList([0xff, 0xff, ...'a.example'.codeUnits]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0x41)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 696); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(696)),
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
