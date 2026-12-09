/// Fuzz campaign for `coding_adventures_rsa_pss_data_block_unmask`,
/// using the in-lane `fuzz` package: hostile bytes choose inputs,
/// masks, outputs, bit counts, and ceilings, and the model asserts
/// unmasking only ever throws [RsaPssDataBlockUnmaskError], stays
/// deterministic, keeps failures atomic, and XORs accepted blocks
/// exactly. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_rsa_pss_data_block_unmask/rsa_pss_data_block_unmask.dart';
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
    final ceiling = 1 + b() % 96;
    final mlen = b() % 100;
    final masked = Uint8List.fromList([for (var i = 0; i < mlen; i++) b()]);
    final asklen = b() % 100;
    final mask = Uint8List.fromList([for (var i = 0; i < asklen; i++) b()]);
    final olen = b() % 100;
    final bits = b() % 12;
    cov.recordEdge(40 + (mlen + asklen + olen + bits) % 64);

    Object run() {
      try {
        final output = Uint8List(olen);
        final unmasked = unmaskRsaPssDataBlock(
            masked, mask, output, bits, RsaPssDataBlockUnmaskPolicy(ceiling));
        return 'OK ${unmasked.dataBlock} ${unmasked.unusedHighBits}';
      } on RsaPssDataBlockUnmaskError catch (e) {
        return e;
      }
    }

    final a = run();
    cov.recordEdge(a is String ? 80 : 81);
    if (run() != a) {
      return OutcomeCrash('flaky-unmask', ['determinism']);
    }
    if (a is String) {
      // Accepted: recompute the XOR independently.
      final output = Uint8List(olen);
      final unmasked = unmaskRsaPssDataBlock(
          masked, mask, output, bits, RsaPssDataBlockUnmaskPolicy(ceiling));
      for (var i = 0; i < olen; i++) {
        var expected = masked[i] ^ mask[i];
        if (i == 0) {
          expected &= 0xFF >> bits;
        }
        if (unmasked.dataBlock[i] != expected) {
          return OutcomeCrash('xor-drift', ['unmask']);
        }
      }
    } else {
      // Failures are atomic.
      final sentinel = Uint8List.fromList(List.filled(olen, 0xa5));
      try {
        unmaskRsaPssDataBlock(
            masked, mask, sentinel, bits, RsaPssDataBlockUnmaskPolicy(ceiling));
      } on RsaPssDataBlockUnmaskError catch (_) {
        for (var i = 0; i < olen; i++) {
          if (sentinel[i] != 0xa5) {
            return OutcomeCrash('dirty-failure', ['atomicity']);
          }
        }
      }
    }
    return const OutcomePass();
  } on RsaPssDataBlockUnmaskError {
    // Unreachable: run() catches every lane error. Any escape is
    // a real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x80, 0xaa, 0x55, 0xff]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 676); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(676)),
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
