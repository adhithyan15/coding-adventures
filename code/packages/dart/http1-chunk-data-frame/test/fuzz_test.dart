/// Fuzz campaign for `coding_adventures_http1_chunk_data_frame`,
/// using the in-lane `fuzz` package: hostile bytes split into an
/// input and a declared size, and the model asserts the decoder
/// only ever throws [Http1ChunkDataFrameError], stays
/// deterministic, and splits accepted frames exactly. Fixed seed,
/// so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_http1_chunk_data_frame/http1_chunk_data_frame.dart';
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
    // Declared size: small values plus limit/overflow corners.
    final mode = b() % 8;
    final size = switch (mode) {
      0 => 0,
      1 => b(),
      2 => 1024 + b(),
      3 => 9223372036854775807,
      _ => b() % 20,
    };
    final cut = b() % (input.length + 1);
    final body = Uint8List.fromList(input.sublist(0, cut));
    cov.recordEdge(40 + (size % 32 + cut) % 32);

    Object? run() {
      try {
        final f = decodeHttp1ChunkDataFrame(
            body, size, Http1ChunkDataFrameLimits(1024));
        return f.toString();
      } on Http1ChunkDataFrameError catch (e) {
        return e;
      }
    }

    final a = run();
    cov.recordEdge(a is String ? 80 : 81);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a is String) {
      // Accepted: re-derive the frame and check the split.
      final f = decodeHttp1ChunkDataFrame(
          body, size, Http1ChunkDataFrameLimits(1024));
      if (f.chunkData.length != size ||
          f.encodedFrame.length != size + 2 ||
          f.chunkData.length + 2 + f.remainder.length != body.length) {
        return OutcomeCrash('bad-split', ['frame']);
      }
      if (body[size] != 0x0D || body[size + 1] != 0x0A) {
        return OutcomeCrash('bad-terminator', ['frame']);
      }
    }
    return const OutcomePass();
  } on Http1ChunkDataFrameError {
    // Unreachable: run() catches every lane error. Any escape is
    // a real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList('secret\r\nnext'.codeUnits),
      Uint8List.fromList('abcd\r'.codeUnits),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 666); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(666)),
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
