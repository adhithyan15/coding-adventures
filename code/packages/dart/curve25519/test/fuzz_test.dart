/// Hostile-input fuzz campaign for the curve25519 lane over the
/// in-lane `fuzz` package: arbitrary scalars/points (all-zero,
/// all-ones, hostile limbs incl. negatives) through x25519 and the
/// field ops. Nothing may throw; everything must be deterministic.
/// Fixed seed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_curve25519/curve25519.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

String hexOf(Uint8List bytes) =>
    bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);

  String run() {
    var cursor = 0;
    int next() => cursor < input.length ? input[cursor++] : 0;
    final out = StringBuffer();
    // Hostile 32-byte scalar/point (padded/truncated to 32).
    Uint8List take32() {
      final bytes = Uint8List(32);
      for (var i = 0; i < 32; i++) {
        bytes[i] = next();
      }
      return bytes;
    }

    final k = take32();
    final u = take32();
    out.write(hexOf(x25519(k, u)));
    out.write(';');
    final checked = x25519Checked(k, u);
    out.write(checked == null ? 'none' : hexOf(checked));
    out.write(';');
    // Hostile field elements (limbs may be negative or huge).
    Fe takeFe() => Fe([
          for (var i = 0; i < 5; i++)
            (next() - 128) * ((next() % 4 == 0) ? (1 << 50) : 1),
        ]);
    final a = takeFe();
    final b = takeFe();
    out.write(hexOf(feAdd(a, b).toBytes()));
    out.write(hexOf(feSub(a, b).toBytes()));
    out.write(hexOf(feMul(a, b).toBytes()));
    out.write(hexOf(feSq(a).toBytes()));
    cov.recordEdge(out.length % 128);
    return out.toString();
  }

  try {
    final a = run();
    // Reset cursor by re-running on the same input (fresh state).
    final b = run();
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    return const OutcomePass();
  } catch (_) {
    // Total over these inputs: any escape is a fail-closed violation.
    return const OutcomeCrash('unexpected-throw', ['curve']);
  }
}

void main() {
  test('fuzz hostile scalars points and limbs', () {
    final corpus = <Uint8List>[
      Uint8List(64),
      Uint8List.fromList(List<int>.filled(64, 0xFF)),
      Uint8List.fromList(List<int>.generate(64, (i) => i)),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(
          maxIterations: 300, seed: BigInt.from(2020), maxInputLen: 128),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(300));
  });
}
