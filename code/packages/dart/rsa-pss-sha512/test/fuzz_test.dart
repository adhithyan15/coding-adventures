/// Fuzz campaign for `coding_adventures_rsa_pss_sha512`,
/// using the in-lane `fuzz` package: hostile bytes choose
/// messages, bit lengths, digests, scratch sizes, and ceilings
/// (raw and layout-structured modes), and the model asserts
/// validation only ever throws [RsaPssSha512Error] or
/// [RsaPssSha512LimitsError], stays deterministic, keeps early
/// failures atomic, and never leaks a dependency error
/// unwrapped. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_mgf1_sha512/rsa_pss_mgf1_sha512.dart'
    as mgf1;
import 'package:coding_adventures_rsa_pss_sha512/rsa_pss_sha512.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

String _hex(Uint8List bytes) {
  final out = StringBuffer();
  for (final byte in bytes) {
    out.write(byte.toRadixString(16).padLeft(2, '0'));
  }
  return out.toString();
}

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
    final mode = b() % 4;
    late final Uint8List encoded;
    late final int bits;
    late final int scratchLength;
    if (mode == 0) {
      final emLen = b() % 280;
      encoded = Uint8List.fromList([for (var i = 0; i < emLen; i++) b()]);
      bits = (b() | (b() << 8) | (b() << 16)) % 2400;
      scratchLength = b() % 280;
    } else {
      // Layout-structured: consistent bit length, cleared
      // forbidden bits, and a 0xbc trailer reach the MGF1 and
      // padding stages.
      final emLen = 130 + (b() % 150);
      final unused = b() % 8;
      encoded = Uint8List.fromList([for (var i = 0; i < emLen; i++) b()]);
      encoded[0] &= 0xff >> unused;
      encoded[emLen - 1] = 0xbc;
      bits = emLen * 8 - unused;
      scratchLength = mode == 1 ? emLen - 65 : b() % 280;
    }
    final digest = Uint8List.fromList([for (var i = 0; i < 64; i++) b()]);
    final ceiling = switch (b() % 6) {
      0 => 0,
      1 => 129,
      2 => 130,
      3 => 256,
      4 => 512,
      _ => 130 + (b() % 500),
    };
    cov.recordEdge(32 + (encoded.length % 32));
    cov.recordEdge(64 + (scratchLength % 32));
    cov.recordEdge(96 + mode);

    String run() {
      final scratch = Uint8List.fromList(List.filled(scratchLength, 0xa5));
      try {
        final limits = RsaPssSha512Limits(ceiling);
        validateRsaPssSha512EncodedMessage(
            encoded, bits, digest, scratch, limits);
        return 'ok:${_hex(scratch)}';
      } on RsaPssSha512Error catch (e) {
        if (e.kind is Sha512Layout ||
            e.kind is DataBlockScratchLengthMismatch) {
          for (var i = 0; i < scratch.length; i++) {
            if (scratch[i] != 0xa5) {
              throw StateError('dirty early failure');
            }
          }
        }
        return '${e.toString()}:${_hex(scratch)}';
      } on RsaPssSha512LimitsError catch (e) {
        return e.toString();
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-validate', ['determinism']);
    }
    return const OutcomePass();
  } on layout.RsaPssEncodedMessageLayoutError {
    return OutcomeCrash('layout-escape', ['plumbing']);
  } on layout.RsaPssEncodedMessageLayoutPolicyError {
    return OutcomeCrash('policy-escape', ['plumbing']);
  } on mgf1.Mgf1Sha512Error {
    return OutcomeCrash('mgf1-escape', ['plumbing']);
  } on mgf1.Mgf1Sha512LimitsError {
    return OutcomeCrash('mgf1-limits-escape', ['plumbing']);
  } on StateError catch (e) {
    return OutcomeCrash(e.message, ['atomicity']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.generate(96, (i) => i)),
      Uint8List.fromList(List<int>.filled(96, 0x00)),
      Uint8List.fromList(List<int>.filled(96, 0xff)),
      Uint8List.fromList(List<int>.generate(96, (i) => (i * 7 + 3) & 0xff)),
      Uint8List.fromList(List<int>.filled(96, 0xbc)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1136); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1136)),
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
