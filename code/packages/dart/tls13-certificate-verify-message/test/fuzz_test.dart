/// Fuzz campaign for
/// `coding_adventures_tls13_certificate_verify_message`, using the
/// in-lane `fuzz` package: hostile bytes are decoded as message
/// bodies, and the model asserts the codec only ever throws
/// [MessageError], stays deterministic, and round-trips every
/// accepted body exactly. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_certificate_verify_message/tls13_certificate_verify_message.dart';
import 'package:test/test.dart';

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  cov.recordEdge(40 + input.length % 32);

  try {
    CertificateVerifyMessage? m1;
    MessageError? e1;
    try {
      m1 = CertificateVerifyMessage.decode(input);
    } on MessageError catch (e) {
      e1 = e;
    }
    cov.recordEdge(m1 == null ? 80 : 81);

    CertificateVerifyMessage? m2;
    MessageError? e2;
    try {
      m2 = CertificateVerifyMessage.decode(input);
    } on MessageError catch (e) {
      e2 = e;
    }
    if ((m1 == null) != (m2 == null) || e1 != e2) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (m1 != null && m2 != null && m1 != m2) {
      return OutcomeCrash('nondeterministic', ['decode']);
    }
    if (m1 != null) {
      // Accepted bodies re-encode byte-exactly.
      final output = Uint8List(m1.encodedLength + 3);
      final encoded = m1.encode(output);
      if (encoded.length != input.length) {
        return OutcomeCrash('length-drift', ['round-trip']);
      }
      for (var i = 0; i < encoded.length; i++) {
        if (encoded[i] != input[i]) {
          return OutcomeCrash('byte-drift', ['round-trip']);
        }
      }
      if (output[encoded.length] != 0 ||
          output[encoded.length + 1] != 0 ||
          output[encoded.length + 2] != 0) {
        return OutcomeCrash('overrun', ['encode']);
      }
    } else {
      // Rejected bodies: every error is one of the two decode
      // failures, and the message text is stable.
      if (e1 is! TruncatedHeader && e1 is! SignatureLengthMismatch) {
        return OutcomeCrash('wrong-error', ['decode']);
      }
      if (e1.toString().isEmpty) {
        return OutcomeCrash('empty-diagnostic', ['decode']);
      }
    }
    return const OutcomePass();
  } on MessageError {
    // Unreachable: both decodes catch MessageError above. Any
    // escape is a real bug.
    return OutcomeCrash('messageerror-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x08, 0x04, 0x00, 0x03, 0xaa, 0xbb, 0xcc]),
      Uint8List.fromList([0x08, 0x04, 0x00, 0x00]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 665); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(665)),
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
