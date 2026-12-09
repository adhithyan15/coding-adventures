/// Fuzz campaign for `coding_adventures_x509_key_usage`,
/// using the in-lane `fuzz` package: hostile bytes frame
/// generic extensions, and the model asserts decoding only ever
/// throws [KeyUsageError] (outer framing and generic-extension
/// failures surface as the deps' exceptions, never wrapped),
/// stays deterministic, and keeps accepted masks to the nonzero
/// nine-bit range. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_key_usage/x509_key_usage.dart';
import 'package:test/test.dart';

Object _run(Uint8List input) {
  try {
    final decoder = Asn1Decoder(Asn1Limits());
    final root = decoder.decodeExact(input);
    final generic = decodeX509Extension(decoder, root);
    return decodeKeyUsage(decoder, generic);
  } on KeyUsageError catch (e) {
    return e;
  } on X509ExtensionError catch (e) {
    return 'EXTENSION ${e.kind} ${e.offset}';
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
    cov.recordEdge(a is KeyUsage ? 80 : 81);
    final b = _run(input);
    if (a != b) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a is KeyUsage) {
      // Accepted masks are nonzero (empty and non-minimal
      // encodings are rejected) and fit nine bits.
      if (a.bits <= 0 || a.bits > 0x1ff) {
        return OutcomeCrash('bad-mask', ['decode']);
      }
    } else if (a is KeyUsageError) {
      if (a.toString().isEmpty || a.offset < 0) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on KeyUsageError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } on X509ExtensionError {
    // Unreachable: _run catches generic-extension failures too.
    return OutcomeCrash('extension-escape', ['plumbing']);
  } on Asn1Exception {
    // Unreachable: _run catches outer framing failures too.
    return OutcomeCrash('framing-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([
        0x30, 0x0b, 0x06, 0x03, 0x55, 0x1d, 0x0f, //
        0x04, 0x04, 0x03, 0x02, 0x07, 0x80,
      ]),
      Uint8List.fromList([
        0x30, 0x0c, 0x06, 0x03, 0x55, 0x1d, 0x0f, //
        0x04, 0x05, 0x03, 0x03, 0x07, 0xff, 0x80,
      ]),
      Uint8List.fromList([
        0x30, 0x0b, 0x06, 0x03, 0x55, 0x1d, 0x13, //
        0x04, 0x04, 0x03, 0x02, 0x07, 0x80,
      ]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 688); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(688)),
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
