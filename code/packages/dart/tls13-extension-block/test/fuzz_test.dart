/// Fuzz campaign for
/// `coding_adventures_tls13_extension_block`, using the
/// in-lane `fuzz` package: hostile bytes become blocks with
/// hostile limits, and the model asserts only
/// [ExtensionBlockError] ever escapes, verdicts stay
/// deterministic, and accepted blocks re-encode losslessly.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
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
    // Shapes cluster on valid frames with hostile outliers.
    final out = <int>[];
    if (b() % 2 == 0) {
      // A length prefix that usually matches, plus entries.
      final body = <int>[];
      final count = b() % 6;
      for (var i = 0; i < count; i++) {
        body.addAll([b(), b()]);
        final len = b() % 12;
        body.addAll([0, len]);
        for (var k = 0; k < len; k++) {
          body.add(b());
        }
      }
      var declared = body.length;
      if (b() % 4 == 0) {
        // Lie about the length.
        declared = (declared + b() + 1) % 70000;
      }
      out.addAll([(declared >> 8) & 0xff, declared & 0xff, ...body]);
    } else {
      final n = b() % 40;
      for (var i = 0; i < n; i++) {
        out.add(b());
      }
    }
    // Hostile trailing bytes sometimes.
    if (b() % 3 == 0) {
      out.add(b());
    }
    final encoded = Uint8List.fromList(out);
    cov.recordEdge(32 + (encoded.length % 32));
    final maxPayload = [0, 1, 7, 64, 65535, 65536][b() % 6];
    final maxCount = [0, 1, 2, 8, 64, 65][b() % 6];

    String run() {
      try {
        final limits = ExtensionBlockLimits(maxPayload, maxCount);
        final block = decodeExtensionBlock(encoded, limits);
        return 'ok:${block.length}:${block.payloadLength}';
      } on ExtensionBlockError catch (e) {
        return 'err:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (!a.startsWith('ok:')) {
      return const OutcomePass();
    }
    // Accepted blocks re-encode losslessly and find agrees.
    final block = decodeExtensionBlock(
      encoded,
      ExtensionBlockLimits(maxPayload, maxCount),
    );
    final rebuilt = <int>[0, 0];
    for (final entry in block.entries) {
      final type = entry.extensionType.wireValue;
      rebuilt.addAll([
        (type >> 8) & 0xff,
        type & 0xff,
        (entry.data.length >> 8) & 0xff,
        entry.data.length & 0xff,
        ...entry.data,
      ]);
      final found = block.find(entry.extensionType);
      if (found == null || found != entry) {
        return OutcomeCrash('find-drift', ['model']);
      }
    }
    final payload = rebuilt.length - 2;
    rebuilt[0] = (payload >> 8) & 0xff;
    rebuilt[1] = payload & 0xff;
    if (rebuilt.length != encoded.length) {
      return OutcomeCrash('reencode-length-drift', ['model']);
    }
    for (var i = 0; i < rebuilt.length; i++) {
      if (rebuilt[i] != encoded[i]) {
        return OutcomeCrash('reencode-drift', ['model']);
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0, 0]),
      Uint8List.fromList([0, 11, 0, 43, 0, 2, 3, 4, 0xff, 0x01, 0, 1, 0xaa]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1336); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1336)),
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
