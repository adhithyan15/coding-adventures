/// Fuzz campaign for `coding_adventures_rsa_pss_encoded_message_layout`,
/// using the in-lane `fuzz` package: hostile bytes frame encoded
/// messages and bit counts, and the model asserts decoding only
/// ever throws [RsaPssEncodedMessageLayoutError], stays
/// deterministic, and keeps accepted layouts coherent. Fixed
/// seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart';
import 'package:test/test.dart';

final _policy = RsaPssEncodedMessageLayoutPolicy(16, 8, 64);

Object _run(Uint8List input) {
  if (input.length < 2) {
    return const RsaPssEncodedMessageLayoutError(
        EncodedMessageLengthMismatch());
  }
  final bits = (input[0] << 8) | input[1];
  final body = Uint8List.sublistView(input, 2);
  try {
    return decodeRsaPssEncodedMessageLayout(body, bits, _policy);
  } on RsaPssEncodedMessageLayoutError catch (e) {
    return e;
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  cov.recordEdge(40 + input.length % 32);

  try {
    final a = _run(input);
    cov.recordEdge(a is ValidatedRsaPssEncodedMessageLayout ? 80 : 81);
    final b = _run(input);
    if (a is ValidatedRsaPssEncodedMessageLayout &&
        b is ValidatedRsaPssEncodedMessageLayout) {
      if (a.encodedMessageBits != b.encodedMessageBits ||
          a.unusedHighBits != b.unusedHighBits) {
        return OutcomeCrash('flaky-decode', ['determinism']);
      }
    } else if (a != b) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a is ValidatedRsaPssEncodedMessageLayout) {
      // Accepted layouts split coherently with a valid trailer.
      if (a.maskedDataBlock.length + a.hash.length + 1 !=
          a.encodedMessage.length) {
        return OutcomeCrash('bad-split', ['decode']);
      }
      if (a.hash.length != 16 || a.saltLength != 8) {
        return OutcomeCrash('bad-fields', ['decode']);
      }
      if (a.encodedMessage.last != rsaPssTrailerField) {
        return OutcomeCrash('bad-trailer', ['decode']);
      }
    } else if (a is RsaPssEncodedMessageLayoutError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on RsaPssEncodedMessageLayoutError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([
        0x02,
        0x10,
        ...List<int>.filled(32, 0),
        ...List<int>.filled(16, 0x22),
        0xbc,
      ]),
      Uint8List.fromList([0x00, 0x00, 0xbc]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 710); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(710)),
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
