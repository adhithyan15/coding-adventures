/// Fuzz campaign for `coding_adventures_ibm704_encoder`,
/// using the in-lane `fuzz` package: hostile bytes feed every
/// encoder operand and transport stream, and the model asserts
/// totality (only lane errors escape), determinism, pack
/// round-trips, and field round-trips. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_ibm704_encoder/ibm704_encoder.dart';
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
    final negative = b() % 2 == 0;
    final opcode = b() | (b() << 8);
    final tag = b();
    final address = b() | (b() << 8);
    final prefix = b();
    cov.recordEdge(40 + (opcode ^ address ^ prefix) % 64);

    final tb = encodeTypeB(negative, opcode, tag, address);
    if (encodeTypeB(negative, opcode, tag, address) != tb) {
      return OutcomeCrash('nondeterministic', ['type-b']);
    }
    if ((tb >> opcodeShift) & opcodeMask != opcode & opcodeMask ||
        (tb >> tagShift) & tagMask != tag & tagMask ||
        tb & addrMask != address & addrMask) {
      return OutcomeCrash('field-loss', ['type-b']);
    }

    Object? ta;
    Object? ta2;
    try {
      ta = encodeTypeA(prefix, address, tag, address);
    } on InvalidTypeAPrefix catch (e) {
      ta = e;
    }
    try {
      ta2 = encodeTypeA(prefix, address, tag, address);
    } on InvalidTypeAPrefix catch (e) {
      ta2 = e;
    }
    if (ta != ta2) {
      return OutcomeCrash('flaky-type-a', ['determinism']);
    }
    cov.recordEdge(ta is int ? 80 : 81);

    // Pack round-trip over the masked word.
    final packed = packWord(tb);
    if (packed.length != 5) {
      return OutcomeCrash('bad-pack-length', ['pack']);
    }
    if (unpackWord(Uint8List.fromList(packed)) != tb) {
      return OutcomeCrash('pack-drift', ['pack']);
    }

    // Stream decode: length-gated, first failure wins.
    final stream = Uint8List.fromList([for (var i = 0; i < b() % 21; i++) b()]);
    Object? s1;
    try {
      s1 = unpackWords(stream);
    } on InvalidLength catch (e) {
      s1 = e;
    } on ReservedNibble catch (e) {
      s1 = e;
    }
    Object? s2;
    try {
      s2 = unpackWords(stream);
    } on InvalidLength catch (e) {
      s2 = e;
    } on ReservedNibble catch (e) {
      s2 = e;
    }
    if ('$s1' != '$s2') {
      return OutcomeCrash('flaky-stream', ['determinism']);
    }
    if (s1 is List<int> && stream.length % bytesPerWord != 0) {
      return OutcomeCrash('accepted-ragged', ['stream']);
    }
    return const OutcomePass();
  } on InvalidTypeAPrefix {
    return OutcomeCrash('prefix-escape', ['plumbing']);
  } on InvalidLength {
    return OutcomeCrash('length-escape', ['plumbing']);
  } on ReservedNibble {
    return OutcomeCrash('nibble-escape', ['plumbing']);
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
/// 681); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(681)),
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
