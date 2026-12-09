/// Fuzz campaign for `coding_adventures_x509_ocsp_cert_id`
/// over the in-lane `fuzz` package: hostile bytes must only
/// fail in declared channels (identifier failures or the
/// framing decoder's own errors; a raw error would be a crash)
/// and must be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_ocsp_cert_id/x509_ocsp_cert_id.dart';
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
    // Shapes: raw hostile bytes, or bytes framed as a
    // SEQUENCE of the input (sometimes truncated).
    final mode = b() % 3;
    final bodyLength = b() % 64;
    final body = Uint8List.fromList(
      [for (var i = 0; i < bodyLength; i++) b()],
    );
    final Uint8List encoded;
    if (mode == 0) {
      encoded = body;
    } else if (mode == 1) {
      encoded = Uint8List.fromList([0x30, body.length, ...body]);
    } else {
      final overlong = body.length + (b() % 8);
      encoded = Uint8List.fromList([0x30, overlong, ...body]);
    }

    String run() {
      try {
        final decoder = Asn1Decoder();
        final value = decodeX509OcspCertId(
          decoder,
          decoder.decodeExact(encoded),
        );
        return 'ok:${value.issuerNameHash.length}:${value.issuerKeyHash.length}:${value.serialNumber.encodedLen}';
      } on X509OcspCertIdError catch (e) {
        return 'cert:${e.kind.debugName}:${e.offset}';
      } on Asn1Exception catch (e) {
        return 'framing:${e.kind.name}:${e.offset}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([1]),
      Uint8List.fromList([0x30, 0x00]),
      Uint8List.fromList([
        0x30, 0x17, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a,
        0x05, 0x00, 0x04, 0x02, 0x11, 0x11, 0x04, 0x02, 0x22, 0x22, 0x02,
        0x02, 0x01, 0x23, //
      ]),
      Uint8List.fromList(List<int>.generate(64, (i) => (i * 5) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1836); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1836)),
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
