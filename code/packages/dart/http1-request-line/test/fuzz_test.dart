/// Fuzz campaign for `coding_adventures_http1_request_line`,
/// using the in-lane `fuzz` package: hostile bytes frame methods
/// and targets, and the model asserts validation only ever throws
/// [Http1RequestLineError], stays deterministic, and encodes
/// accepted lines exactly. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_http1_request_line/http1_request_line.dart';
import 'package:test/test.dart';

final _limits = Http1RequestLineLimits(32, 128, 256);

Object _run(Uint8List input) {
  final split = input.isEmpty ? 0 : input[0] % (input.length + 1);
  final at = split.clamp(1, input.length).toInt();
  final method = Uint8List.sublistView(input, 1, at);
  final target = Uint8List.sublistView(input, at);
  final version = input.length > 2 && input[2] % 2 == 1
      ? Http1RequestVersion.http11
      : Http1RequestVersion.http10;
  try {
    return validateHttp1RequestLine(method, target, version, _limits);
  } on Http1RequestLineError catch (e) {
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
    cov.recordEdge(a is Http1RequestLine ? 80 : 81);
    final b = _run(input);
    // Values carry no `==` (like the reference, which derives no
    // `PartialEq` for them), so determinism compares field by field.
    final same = a is Http1RequestLine && b is Http1RequestLine
        ? a.encodedLength == b.encodedLength && a.toString() == b.toString()
        : a == b;
    if (!same) {
      return OutcomeCrash('flaky-validate', ['determinism']);
    }
    if (a is Http1RequestLine) {
      // Accepted lines encode to `method target version CRLF`
      // exactly, and short outputs fail cleanly.
      final output = Uint8List(a.encodedLength);
      final encoded = encodeHttp1RequestLine(a, output);
      if (encoded.length != a.method.length + a.target.length + 12) {
        return OutcomeCrash('bad-length', ['decode']);
      }
      if (!_startsWith(encoded, a.method)) {
        return OutcomeCrash('bad-bytes', ['decode']);
      }
      try {
        encodeHttp1RequestLine(a, Uint8List(a.encodedLength - 1));
        return OutcomeCrash('short-accepted', ['decode']);
      } on OutputTooSmall {
        // Expected.
      }
    } else if (a is Http1RequestLineError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on Http1RequestLineError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

bool _startsWith(Uint8List haystack, Uint8List needle) {
  if (haystack.length < needle.length) {
    return false;
  }
  for (var index = 0; index < needle.length; index++) {
    if (haystack[index] != needle[index]) {
      return false;
    }
  }
  return true;
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x05, 0x01, ...'POST/token'.codeUnits]),
      Uint8List.fromList([0x04, 0x00, ...'GET/'.codeUnits]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0x41)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 701); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(701)),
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
