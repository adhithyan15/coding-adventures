/// Hostile-input fuzz campaign for `coding_adventures_base64`, using the
/// in-lane `fuzz` package: raw bytes map straight to Latin-1 text (every
/// byte value reachable, exercising all four error kinds) and drive
/// [decode] on every alphabet. Only [DecodeError] may escape; every
/// successful run must agree with a second run. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_base64/base64.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

final _alphabets = [standard, standardNoPad, urlSafe, urlSafeNoPad];

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = String.fromCharCodes(input);
  cov.recordEdge(input.length % 64);
  for (var a = 0; a < _alphabets.length; a++) {
    final alphabet = _alphabets[a];
    String run() {
      final decoded = decode(text, alphabet);
      return '${decoded.length}';
    }

    try {
      final first = run();
      cov.recordEdge(100 + a * 16 + (first.length % 16));
      if (run() != first) {
        return const OutcomeCrash('model-divergence', ['nondeterministic']);
      }
    } on InvalidByte catch (e) {
      cov.recordEdge(200 + (e.offset % 16));
    } on InvalidLength {
      cov.recordEdge(216);
    } on InvalidPadding catch (e) {
      cov.recordEdge(220 + (e.offset % 16));
    } on NonCanonical {
      cov.recordEdge(236);
    } catch (_) {
      return const OutcomeCrash('model-divergence', ['unexpected-throw']);
    }
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final report = fuzzTarget(
      [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList('TWFu'.codeUnits),
        Uint8List.fromList('Zg=='.codeUnits),
        Uint8List.fromList('Zh=='.codeUnits),
        Uint8List.fromList('Zm9v*mFy'.codeUnits),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      ],
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(5310)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  });
}
