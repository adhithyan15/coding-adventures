/// Fuzz campaign for `coding_adventures_armv7_encoder`,
/// using the in-lane `fuzz` package: hostile bytes feed register
/// indices and immediates, and the model asserts totality
/// (encoding never throws), determinism, u32 range, and field
/// round-trips. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_armv7_encoder/armv7_encoder.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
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
    // Two bytes per operand pair, plus wide modes that assemble
    // multi-byte and negative ints.
    final a = b() | (b() % 2 == 0 ? 0 : b() << 8) | (b() % 5 == 0 ? -256 : 0);
    final c = b() | (b() % 3 == 0 ? b() << 16 : 0);
    cov.recordEdge(40 + j % 32);

    final imm1 = encodeMovImm(a, c);
    final reg1 = encodeMovReg(a, c);
    cov.recordEdge(80 + (imm1 ^ reg1) % 64);
    if (encodeMovImm(a, c) != imm1 || encodeMovReg(a, c) != reg1) {
      return OutcomeCrash('nondeterministic', ['encode']);
    }
    for (final word in [imm1, reg1]) {
      if (word < 0 || word >= 0x100000000) {
        return OutcomeCrash('out-of-range', ['u32']);
      }
    }
    if ((imm1 >> 12) & 0xF != a & 0xF || imm1 & 0xFF != c & 0xFF) {
      return OutcomeCrash('field-loss', ['imm']);
    }
    if ((reg1 >> 12) & 0xF != a & 0xF || reg1 & 0xF != c & 0xF) {
      return OutcomeCrash('field-loss', ['reg']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 663); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(663)),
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
