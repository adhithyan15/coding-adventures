/// Fuzz campaign for `coding_adventures_http1_response_head`,
/// using the in-lane `fuzz` package: hostile bytes frame
/// response heads, and the model asserts decoding only ever
/// throws [Http1ResponseHeadError], stays deterministic, and
/// keeps accepted heads consistent. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_http1_response_head/http1_response_head.dart';
import 'package:test/test.dart';

final _limits = Http1ResponseHeadLimits(1024, 256, 8);

Object _run(Uint8List input) {
  try {
    return decodeHttp1ResponseHead(input, _limits);
  } on Http1ResponseHeadError catch (e) {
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
    cov.recordEdge(a is Http1ResponseHead ? 80 : 81);
    final b = _run(input);
    // Heads carry no `==` (like the reference, which derives no
    // `PartialEq` for them), so determinism compares field by field.
    final same = a is Http1ResponseHead && b is Http1ResponseHead
        ? a.toString() == b.toString() &&
            a.encodedHead.length == b.encodedHead.length &&
            a.bodyTail.length == b.bodyTail.length &&
            a.headers.length == b.headers.length
        : a == b;
    if (!same) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a is Http1ResponseHead) {
      // Accepted heads split the input exactly, stay within the
      // header budget, and carry a valid status code.
      if (a.encodedHead.length + a.bodyTail.length != input.length) {
        return OutcomeCrash('bad-split', ['decode']);
      }
      if (a.headers.length > _limits.maximumHeaders) {
        return OutcomeCrash('bad-count', ['decode']);
      }
      if (a.statusCode < 100 || a.statusCode > 599) {
        return OutcomeCrash('bad-status', ['decode']);
      }
      for (final header in a.headers) {
        if (header.name.isEmpty) {
          return OutcomeCrash('empty-name', ['decode']);
        }
      }
    } else if (a is Http1ResponseHeadError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on Http1ResponseHeadError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList('HTTP/1.1 200 OK\r\n\r\n'.codeUnits),
      Uint8List.fromList(
          'HTTP/1.1 200 OK\r\nContent-Type: text\r\n\r\nbody'.codeUnits),
      Uint8List.fromList('HTTP/1.1 200 OK\r\n'.codeUnits),
      Uint8List.fromList('HTTP/1.1 200 OK\r'.codeUnits),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0x41)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 705); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(705)),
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
