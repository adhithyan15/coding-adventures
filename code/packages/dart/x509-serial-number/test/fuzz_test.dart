/// Fuzz campaign for `coding_adventures_x509_serial_number`,
/// using the in-lane `fuzz` package: hostile bytes frame DER
/// elements, and the model asserts decoding only ever throws
/// [X509SerialNumberError] (outer framing failures surface as the
/// dep's [Asn1Exception], never wrapped), stays deterministic, and
/// keeps accepted values within the bound. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_serial_number/x509_serial_number.dart';
import 'package:test/test.dart';

Object _run(Uint8List input) {
  try {
    final decoder = Asn1Decoder(Asn1Limits());
    final serial = decodeX509SerialNumber(decoder.decodeExact(input));
    return serial;
  } on X509SerialNumberError catch (e) {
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
    cov.recordEdge(a is X509SerialNumber ? 80 : 81);
    final b = _run(input);
    if (a != b) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a is X509SerialNumber) {
      if (a.encodedLen > maxSerialNumberOctets ||
          a.encodedLen < 1 ||
          a.magnitude.length > a.encodedLen ||
          a.magnitude.isEmpty) {
        return OutcomeCrash('bound-violation', ['accept']);
      }
      // Magnitude is the encoded value minus at most one leading
      // zero octet.
      final ev = a.encodedValue;
      final mag = a.magnitude;
      final stripped = ev[0] == 0 ? ev.length - 1 : ev.length;
      if (mag.length != stripped) {
        return OutcomeCrash('magnitude-shape', ['accept']);
      }
    } else if (a is X509SerialNumberError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('empty-diagnostic', ['error']);
      }
    }
    return const OutcomePass();
  } on X509SerialNumberError {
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
      Uint8List.fromList([0x02, 0x03, 0x01, 0x23, 0x45]),
      Uint8List.fromList([0x02, 0x03, 0x00, 0x80, 0x01]),
      Uint8List.fromList([0x02, 0x01, 0x00]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 668); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(668)),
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
