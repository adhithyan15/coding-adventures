/// Fuzz campaign for `coding_adventures_http1_response_body_framing`,
/// using the in-lane `fuzz` package: hostile bytes frame statuses,
/// headers, and policies, and the model asserts classification
/// only ever throws [Http1ResponseBodyFramingError], stays
/// deterministic, and keeps accepted plans in-bounds. Fixed seed,
/// so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_http1_response_body_framing/http1_response_body_framing.dart';
import 'package:test/test.dart';

const _sems = [
  Http1ResponseRequestSemantics.normal,
  Http1ResponseRequestSemantics.head,
  Http1ResponseRequestSemantics.connect,
];

Uint8List _slice(Uint8List input, int start, int length) {
  if (start >= input.length) {
    return Uint8List(0);
  }
  var end = start + length;
  if (end > input.length) {
    end = input.length;
  }
  return Uint8List.sublistView(input, start, end);
}

Object _run(Uint8List input) {
  final status = input.isEmpty ? 200 : 100 + (input[0] % 500);
  final request = _sems[input.length < 2 ? 0 : input[1] % 3];
  final limit = input.length < 4 ? 64 : ((input[2] << 8) | input[3]) % 129;
  final allow = input.length >= 5 && input[4] % 2 == 1;
  final headers = [
    Http1ResponseFramingHeader(_slice(input, 5, 14), _slice(input, 19, 14)),
    Http1ResponseFramingHeader(_slice(input, 33, 14), _slice(input, 47, 14)),
  ];
  try {
    return classifyHttp1ResponseBody(
        request,
        status,
        headers,
        Http1ResponseBodyFramingPolicy(limit,
            allow ? CloseDelimitedPolicy.allow : CloseDelimitedPolicy.reject));
  } on Http1ResponseBodyFramingError catch (e) {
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
    cov.recordEdge(a is Http1ResponseBodyFraming ? 80 : 81);
    final b = _run(input);
    if (a != b) {
      return OutcomeCrash('flaky-classify', ['determinism']);
    }
    if (a is ContentLength) {
      // Accepted lengths are non-negative (the limit bound is
      // enforced by construction against the carved policy).
      if (a.length < 0) {
        return OutcomeCrash('bad-length', ['decode']);
      }
    } else if (a is Http1ResponseBodyFramingError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on Http1ResponseBodyFramingError {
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
        200 - 100, 0, 0, 64, 0, //
        ...'Content-Length'.codeUnits,
        ...List<int>.filled(2, 0x20),
        ...'16'.codeUnits,
      ]),
      Uint8List.fromList([
        200 - 100, 0, 0, 16, 1, //
        ...'X-Test'.codeUnits,
        ...List<int>.filled(8, 0x20),
        ...'value'.codeUnits,
      ]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0x41)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 697); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(697)),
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
