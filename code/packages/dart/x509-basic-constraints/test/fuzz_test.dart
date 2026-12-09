/// Fuzz campaign for `coding_adventures_x509_basic_constraints`,
/// using the in-lane `fuzz` package: hostile bytes frame
/// generic extensions, and the model asserts decoding only ever
/// throws [BasicConstraintsError] (outer framing and
/// generic-extension failures surface as the deps' exceptions,
/// never wrapped), stays deterministic, and keeps accepted
/// values consistent. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_basic_constraints/x509_basic_constraints.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:test/test.dart';

Object _run(Uint8List input) {
  try {
    final decoder = Asn1Decoder(Asn1Limits());
    final root = decoder.decodeExact(input);
    final generic = decodeX509Extension(decoder, root);
    return decodeBasicConstraints(decoder, generic);
  } on BasicConstraintsError catch (e) {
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
    cov.recordEdge(a is BasicConstraints ? 80 : 81);
    final b = _run(input);
    if (a != b) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a is BasicConstraints) {
      // Accepted values are consistent: a path length implies
      // cA, and every retained integer is non-empty.
      final pathLen = a.pathLenConstraint;
      if (pathLen != null && !a.isCa) {
        return OutcomeCrash('path-without-ca', ['decode']);
      }
      if (pathLen != null && pathLen.signedBytes.isEmpty) {
        return OutcomeCrash('empty-pathlen', ['decode']);
      }
    } else if (a is BasicConstraintsError) {
      if (a.toString().isEmpty || a.offset < 0) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on BasicConstraintsError {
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
        0x30, 0x09, 0x06, 0x03, 0x55, 0x1d, 0x13, //
        0x04, 0x02, 0x30, 0x00,
      ]),
      Uint8List.fromList([
        0x30, 0x0c, 0x06, 0x03, 0x55, 0x1d, 0x13, //
        0x04, 0x05, 0x30, 0x03, 0x01, 0x01, 0xff,
      ]),
      Uint8List.fromList([
        0x30, 0x0f, 0x06, 0x03, 0x55, 0x1d, 0x13, //
        0x04, 0x08, 0x30, 0x06, 0x01, 0x01, 0xff, 0x02, 0x01, 0x03,
      ]),
      Uint8List.fromList([
        0x30, 0x0b, 0x06, 0x03, 0x55, 0x1d, 0x0f, //
        0x04, 0x04, 0x03, 0x02, 0x07, 0x80,
      ]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 698); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(698)),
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
