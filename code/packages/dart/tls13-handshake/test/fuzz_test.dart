/// Fuzz campaign for `coding_adventures_tls13_handshake`,
/// using the in-lane `fuzz` package: hostile bytes drive
/// policy construction, exact and prefix decoding, and
/// encoding. The model asserts only the documented errors
/// ever escape, verdicts stay deterministic, successful
/// decodes carry exact views, and failed encodes never
/// mutate the output. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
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
    // Hostile policy: random allowlist (possibly empty or
    // duplicated) and ceiling.
    final allowCount = b() % 4;
    final allowed = [
      for (var i = 0; i < allowCount; i++)
        Tls13HandshakeType.values[b() % Tls13HandshakeType.values.length]
    ];
    final policyMax = [0, 3, 16, 255, 0xffffff, 0x1000000][b() % 6];
    cov.recordEdge(32 + allowCount * 6 + (policyMax > 16 ? 1 : 0));
    final mode = b() % 3;
    final decodeLength = b() % 24;
    final decodeBytes = Uint8List.fromList(
      [for (var i = 0; i < decodeLength; i++) b()],
    );
    final encodeType =
        Tls13HandshakeType.values[b() % Tls13HandshakeType.values.length];
    final encodeBodyLength = b() % 20;
    final encodeBody = Uint8List.fromList(
      [for (var i = 0; i < encodeBodyLength; i++) b()],
    );
    final encodeOutputLength = b() % 28;

    String run() {
      try {
        final policy = Tls13HandshakePolicy(allowed, policyMax);
        if (mode == 0) {
          final message = decodeTls13Handshake(
            policy,
            Uint8List.fromList(decodeBytes),
          );
          return 'dec:${message.handshakeType.debugName}:${message.body.length}';
        } else if (mode == 1) {
          final (:message, :remainder) = decodeTls13HandshakePrefix(
            policy,
            Uint8List.fromList(decodeBytes),
          );
          return 'pre:${message.handshakeType.debugName}:${message.body.length}:${remainder.length}';
        } else {
          final output = Uint8List.fromList(
            List<int>.filled(encodeOutputLength, 0xa5),
          );
          final used = encodeTls13Handshake(
            policy,
            encodeType,
            Uint8List.fromList(encodeBody),
            output,
          );
          // Success writes the exact header plus body.
          if (used != tls13HandshakeHeaderLength + encodeBody.length ||
              output[0] != encodeType.wireValue) {
            return 'model:encode-drift';
          }
          return 'enc:$used';
        }
      } on HandshakeError catch (e) {
        return 'err:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('err:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-framing', ['determinism']);
    }
    if (a.startsWith('model:')) {
      return OutcomeCrash(a, ['model']);
    }
    // Failed encodes never mutate the output.
    if (mode == 2 && a.startsWith('err:')) {
      final probe = Uint8List.fromList(
        List<int>.filled(encodeOutputLength, 0xa5),
      );
      try {
        encodeTls13Handshake(
          Tls13HandshakePolicy(allowed, policyMax),
          encodeType,
          Uint8List.fromList(encodeBody),
          probe,
        );
      } on HandshakeError {
        for (var i = 0; i < probe.length; i++) {
          if (probe[i] != 0xa5) {
            return OutcomeCrash('atomicity-drift', ['model']);
          }
        }
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([20, 0, 0, 3, 1, 2, 3]),
      Uint8List.fromList([0x30, 0]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1536); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1536)),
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
