/// Fuzz campaign for `coding_adventures_http1_chunk_size_line`,
/// using the in-lane `fuzz` package: hostile bytes frame size
/// lines, and the model asserts decoding only ever throws
/// [Http1ChunkSizeLineError], stays deterministic, and keeps
/// accepted sizes within the caller limits. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_http1_chunk_size_line/http1_chunk_size_line.dart';
import 'package:test/test.dart';

final _limits = Http1ChunkSizeLineLimits(32, 4096);

Object _run(Uint8List input) {
  try {
    return decodeHttp1ChunkSizeLine(input, _limits);
  } on Http1ChunkSizeLineError catch (e) {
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
    cov.recordEdge(a is Http1ChunkSizeLine ? 80 : 81);
    final b = _run(input);
    // Values carry no `==` (like the reference, which derives no
    // `PartialEq` for them), so determinism compares field by field.
    final same = a is Http1ChunkSizeLine && b is Http1ChunkSizeLine
        ? a.chunkSize == b.chunkSize &&
            a.encodedLine.length == b.encodedLine.length &&
            a.remainder.length == b.remainder.length
        : a == b;
    if (!same) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a is Http1ChunkSizeLine) {
      // Accepted sizes fit the caller window, and the encoded
      // line covers the size plus CRLF exactly.
      if (a.chunkSize < 0 || a.chunkSize > _limits.maximumChunkBytes) {
        return OutcomeCrash('bad-size', ['decode']);
      }
      if (a.encodedLine.length + a.remainder.length != input.length) {
        return OutcomeCrash('bad-split', ['decode']);
      }
    } else if (a is Http1ChunkSizeLineError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on Http1ChunkSizeLineError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList('0\r\n'.codeUnits),
      Uint8List.fromList('a\r\n0123456789'.codeUnits),
      Uint8List.fromList('FF\r\nbody'.codeUnits),
      Uint8List.fromList('4;name=value\r\n'.codeUnits),
      Uint8List.fromList('4\r'.codeUnits),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 691); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(691)),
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
