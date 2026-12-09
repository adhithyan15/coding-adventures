/// Fuzz campaign for `coding_adventures_x509_certificate_version`,
/// using the in-lane `fuzz` package: hostile bytes frame explicit
/// wrappers, and the model asserts decoding only ever throws
/// [X509CertificateVersionError] (outer framing failures surface
/// as the dep's [Asn1Exception], never wrapped), stays
/// deterministic, and keeps accepted values to v2/v3. Fixed seed,
/// so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_certificate_version/x509_certificate_version.dart';
import 'package:test/test.dart';

Object _run(Uint8List input) {
  try {
    final decoder = Asn1Decoder(Asn1Limits());
    final root = decoder.decodeExact(input);
    return decodeExplicitX509CertificateVersion(decoder, root);
  } on X509CertificateVersionError catch (e) {
    return e;
  } on Asn1Exception catch (e) {
    return 'FRAMING ${e.kind} ${e.offset}';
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
    cov.recordEdge(a is X509CertificateVersion ? 80 : 81);
    final b = _run(input);
    if (a != b) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a is X509CertificateVersion) {
      // Only explicitly encoded v2/v3 are accepted (v1 is the
      // omitted default and is rejected when explicit).
      if (a != X509CertificateVersion.v2 && a != X509CertificateVersion.v3) {
        return OutcomeCrash('accepted-v1', ['decode']);
      }
    } else if (a is X509CertificateVersionError) {
      if (a.toString().isEmpty || a.offset < 0) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on X509CertificateVersionError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } on Asn1Exception {
    // Unreachable: _run catches outer framing failures too.
    return OutcomeCrash('framing-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0xa0, 0x03, 0x02, 0x01, 0x02]),
      Uint8List.fromList([0xa0, 0x03, 0x02, 0x01, 0x00]),
      Uint8List.fromList([0xa0, 0x03, 0x02, 0x01, 0xff]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 672); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(672)),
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
