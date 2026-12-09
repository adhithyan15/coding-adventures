/// Fuzz campaign for `coding_adventures_tls13_inner_plaintext`
/// over the in-lane `fuzz` package: hostile values and
/// capacities must only fail in declared channels and must
/// be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';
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
    final mask = b() % 8;
    final allowed = [
      if (mask & 1 == 1) TlsContentType.alert,
      if (mask & 2 == 2) TlsContentType.handshake,
      if (mask & 4 == 4) TlsContentType.applicationData,
    ];
    final maxEncoded = 1 + (b() % 40);
    final type = [
      TlsContentType.alert,
      TlsContentType.handshake,
      TlsContentType.applicationData,
      TlsContentType.changeCipherSpec,
    ][b() % 4];
    final contentLength = b() % 24;
    final content =
        Uint8List.fromList([for (var i = 0; i < contentLength; i++) b()]);
    final padLength = b() % 24;
    final capacity = b() % 48;
    final decodeBytes =
        Uint8List.fromList([for (var i = 0, n = b() % 32; i < n; i++) b()]);

    String run() {
      try {
        final policy = Tls13InnerPlaintextPolicy(allowed, maxEncoded);
        final output = Uint8List(capacity);
        try {
          final length = encodeTls13InnerPlaintext(
            policy,
            type,
            content,
            padLength,
            output,
          );
          try {
            final decoded = decodeTls13InnerPlaintext(
              policy,
              Uint8List.sublistView(output, 0, length),
            );
            var checksum = decoded.content.length;
            checksum += decoded.paddingLength;
            checksum += decoded.contentType.index;
            return 'ok:$checksum';
          } on InnerPlaintextError catch (e) {
            return 'decode:${e.kind.debugName}';
          }
        } on InnerPlaintextError catch (e) {
          return 'encode:${e.kind.debugName}';
        }
      } on InnerPlaintextError catch (e) {
        return 'policy:${e.kind.debugName}';
      }
    }

    // Also decode the hostile bytes directly (the encode
    // path above only decodes its own output).
    String runDecode() {
      try {
        final policy = Tls13InnerPlaintextPolicy(allowed, maxEncoded);
        try {
          final decoded = decodeTls13InnerPlaintext(policy, decodeBytes);
          return 'ok:${decoded.content.length}:${decoded.paddingLength}';
        } on InnerPlaintextError catch (e) {
          return 'decode:${e.kind.debugName}';
        }
      } on InnerPlaintextError catch (e) {
        return 'policy:${e.kind.debugName}';
      }
    }

    final a = '${run()}|${runDecode()}';
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = '${run()}|${runDecode()}';
    if (a != c) {
      return OutcomeCrash('flaky-codec', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([23]),
      Uint8List.fromList([1, 2, 22, 0, 0]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1716); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1716)),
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
