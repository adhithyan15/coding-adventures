/// Fuzz campaign for `coding_adventures_tls13_key_update_message`,
/// using the in-lane `fuzz` package: hostile bytes choose
/// bodies, requests, and output sizes, and the model asserts the
/// codec only ever throws [KeyUpdateError], stays deterministic,
/// keeps failures atomic, and round-trips successes. Fixed seed,
/// so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_key_update_message/tls13_key_update_message.dart';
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
    final bodyLen = b() % 8;
    final body = Uint8List.fromList([for (var i = 0; i < bodyLen; i++) b()]);
    final request =
        KeyUpdateRequest.values[b() % KeyUpdateRequest.values.length];
    final outputLen = b() % 8;
    cov.recordEdge(32 + (bodyLen % 32));
    cov.recordEdge(64 + (outputLen % 32));

    String run() {
      final decode = (() {
        try {
          return 'decode:${decodeKeyUpdate(body)}';
        } on KeyUpdateError catch (e) {
          return 'decode:$e';
        }
      })();
      final output = Uint8List.fromList(List.filled(outputLen, 0xa5));
      final encode = (() {
        try {
          final used = encodeKeyUpdate(request, output);
          final rest = output.sublist(used).every((byte) => byte == 0xa5);
          if (!rest || used != keyUpdateBodyLength) {
            throw StateError('encode-shape drift');
          }
          if (decodeKeyUpdate(output.sublist(0, used)) != request) {
            throw StateError('round-trip drift');
          }
          return 'encode:$used:${output[0]}';
        } on KeyUpdateError catch (e) {
          if (!output.every((byte) => byte == 0xa5)) {
            throw StateError('dirty encode failure');
          }
          return 'encode:$e';
        }
      })();
      return '$decode|$encode';
    }

    final a = run();
    cov.recordEdge(a.contains('updateRequested') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-codec', ['determinism']);
    }
    return const OutcomePass();
  } on StateError catch (e) {
    return OutcomeCrash(e.message, ['model']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList([1]),
      Uint8List.fromList([2]),
      Uint8List.fromList([0, 0]),
      Uint8List.fromList(List<int>.filled(8, 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1166); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1166)),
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
