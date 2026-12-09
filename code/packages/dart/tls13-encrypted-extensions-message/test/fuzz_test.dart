/// Fuzz campaign for
/// `coding_adventures_tls13_encrypted_extensions_message`,
/// using the in-lane `fuzz` package: hostile bytes become
/// bodies with hostile limits, and the model asserts only
/// [ExtensionBlockError] ever escapes, verdicts stay
/// deterministic, and accepted messages borrow the input.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_encrypted_extensions_message/tls13_encrypted_extensions_message.dart';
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
    final n = b() % 40;
    final body = Uint8List.fromList(
      [for (var i = 0; i < n; i++) b()],
    );
    cov.recordEdge(32 + (body.length % 32));
    final maxPayload = [0, 1, 64, 65535, 65536][b() % 5];
    final maxCount = [0, 1, 8, 64, 65][b() % 5];

    String run() {
      try {
        final limits = ExtensionBlockLimits(maxPayload, maxCount);
        final message = decodeEncryptedExtensionsMessage(body, limits);
        return 'ok:${message.extensions.length}:$message';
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
    if (a.startsWith('ok:')) {
      final message = decodeEncryptedExtensionsMessage(
        body,
        ExtensionBlockLimits(maxPayload, maxCount),
      );
      if (!identical(message.body, body)) {
        return OutcomeCrash('body-not-borrowed', ['model']);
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
      Uint8List.fromList(
        [0, 11, 0, 16, 0, 2, 0xaa, 0xbb, 0xff, 0x01, 0, 1, 0xcc],
      ),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1346); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1346)),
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
