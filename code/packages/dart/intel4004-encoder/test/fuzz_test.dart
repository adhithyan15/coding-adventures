/// Fuzz campaign for `coding_adventures_intel4004_encoder`,
/// using the in-lane `fuzz` package: hostile bytes feed every
/// encoder operand, and the model asserts totality (encoding
/// never throws), determinism, u8 bytes, and field round-trips.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_intel4004_encoder/intel4004_encoder.dart';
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
    final a = b() | (b() << 8);
    final c = b() | (b() % 2 == 0 ? b() << 8 : 0);
    cov.recordEdge(40 + (a ^ c) % 64);

    final ldm = encodeLdm(a);
    final ld = encodeLd(a);
    final xch = encodeXch(a);
    final jun = encodeJun(a);
    final fim = encodeFim(a, c);
    final src = encodeSrc(a);
    final wr = encodeWrStatus(a);
    final rd = encodeRdStatus(a);
    cov.recordEdge(80 + (ldm ^ jun[1] ^ fim[1]) % 64);

    if (encodeLdm(a) != ldm ||
        encodeLd(a) != ld ||
        encodeXch(a) != xch ||
        encodeSrc(a) != src ||
        encodeWrStatus(a) != wr ||
        encodeRdStatus(a) != rd) {
      return OutcomeCrash('nondeterministic', ['encode']);
    }
    final jun2 = encodeJun(a);
    final fim2 = encodeFim(a, c);
    if (jun2[0] != jun[0] ||
        jun2[1] != jun[1] ||
        fim2[0] != fim[0] ||
        fim2[1] != fim[1]) {
      return OutcomeCrash('nondeterministic', ['encode2']);
    }
    for (final byte in [
      ldm,
      ld,
      xch,
      src,
      wr,
      rd,
      ...jun,
      ...fim,
      encodeWrm(),
      encodeRdm(),
      encodeDcl(),
    ]) {
      if (byte < 0 || byte >= 256) {
        return OutcomeCrash('out-of-range', ['u8']);
      }
    }
    if (ldm & 0xF != a & 0xF ||
        (((jun[0] & 0xF) << 8) | jun[1]) != a & 0xFFF ||
        fim[1] != c & 0xFF ||
        wr & 0x3 != a & 0x3) {
      return OutcomeCrash('field-loss', ['fields']);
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
/// 673); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(673)),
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
