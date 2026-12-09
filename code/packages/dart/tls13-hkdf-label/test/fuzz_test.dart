/// Fuzz campaign for `coding_adventures_tls13_hkdf_label`,
/// using the in-lane `fuzz` package: hostile bytes choose an
/// operation and its inputs, and the model asserts only the
/// documented errors ever escape, verdicts stay
/// deterministic, and failures preserve the output sentinel.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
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

  Uint8List chunk(int max) {
    // Lengths cluster on the framing bounds with outliers.
    final pick = b() % 10;
    final length = [0, 1, 2, 16, 32, 48, 249, 250, 255, 256][pick] % (max + 1);
    return Uint8List.fromList(
      [for (var i = 0; i < length; i++) b()],
    );
  }

  try {
    final algorithm =
        b() % 2 == 0 ? FixedHkdfHash.sha256 : FixedHkdfHash.sha384;
    cov.recordEdge(32 + (algorithm == FixedHkdfHash.sha256 ? 0 : 1));
    final prk = hkdfExtractFixed(chunk(32), chunk(32), algorithm);
    try {
      final op = b() % 3;
      cov.recordEdge(64 + op);
      final label = chunk(260);
      final context = chunk(260);
      final outLength = [0, 1, 16, 31, 32, 33, 48, 49, 96, 97][b() % 10];

      String run(Uint8List output) {
        try {
          if (op == 0) {
            final framed = HkdfLabel(output.length, label, context);
            final encoded = framed.encode(output);
            return 'ok:${encoded.length}';
          } else if (op == 1) {
            hkdfExpandLabelFixed(prk, label, context, output);
            return 'ok:${output.length}';
          } else {
            deriveSecretFromTranscriptHashFixed(
              prk,
              label,
              context,
              output,
            );
            return 'ok:${output.length}';
          }
        } on HkdfLabelError catch (e) {
          return 'err:label:$e';
        } on HkdfExpandLabelError catch (e) {
          return 'err:expand:$e';
        } on DeriveSecretError catch (e) {
          return 'err:derive:$e';
        }
      }

      final first = Uint8List.fromList(List.filled(outLength, 0xa5));
      final second = Uint8List.fromList(List.filled(outLength, 0xa5));
      final a = run(first);
      cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
      final c = run(second);
      if (a != c) {
        return OutcomeCrash('flaky-op', ['determinism']);
      }
      if (!a.startsWith('ok:')) {
        // Public failures preserve the sentinel; the
        // unreachable PRF path would wipe instead.
        if (first.any((byte) => byte != 0xa5 && byte != 0) ||
            second.any((byte) => byte != 0xa5 && byte != 0)) {
          return OutcomeCrash('failure-corrupted-output', ['model']);
        }
      }
      return const OutcomePass();
    } finally {
      prk.dispose();
    }
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0, 3, 107, 101, 121, 0, 16]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
      Uint8List.fromList([1, 7, 100, 101, 114, 105, 118, 101, 100, 32]),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1376); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1376)),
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
