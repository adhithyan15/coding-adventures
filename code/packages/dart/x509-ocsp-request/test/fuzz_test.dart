/// Fuzz campaign for `coding_adventures_x509_ocsp_request`
/// over the in-lane `fuzz` package: hostile blobs must only
/// fail in the declared channel ([X509OcspRequestError]),
/// successes must encode byte-exactly, and runs must be
/// deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_ocsp_request/x509_ocsp_request.dart';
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

  String run() {
    final mark = j;
    j = 0;
    try {
      // Blob: raw hostile bytes, or a mutated valid cert-id.
      final Uint8List blob;
      if (b() % 2 == 0 || input.length < 8) {
        final len = b() % 64;
        blob = Uint8List.fromList([for (var i = 0; i < len; i++) b()]);
      } else {
        final base = _validCertId();
        blob = Uint8List.fromList(base);
        final edits = 1 + (b() % 3);
        for (var i = 0; i < edits; i++) {
          blob[b() % blob.length] = b();
        }
      }
      cov.recordEdge(32 + (blob.length % 16));
      final ValidatedX509OcspRequestCertId validated;
      try {
        validated = validateX509OcspRequestCertId(blob, Asn1Limits());
      } on X509OcspRequestError catch (e) {
        return 'refuse:${e.kind.debugName}';
      }
      // Success: exact and over-long buffers encode identically;
      // short buffers refuse without touching output.
      final exact = Uint8List(validated.encodedRequestLen);
      final first = encodeUnsignedX509OcspRequest(validated, exact);
      final roomy = Uint8List.fromList([
        ...List.filled(validated.encodedRequestLen, 0),
        0xa5,
        0xa5,
      ]);
      final second = encodeUnsignedX509OcspRequest(validated, roomy);
      if (!_bytesEqual(first.encoded, second.encoded)) {
        return 'MODEL-MISMATCH';
      }
      if (roomy.sublist(validated.encodedRequestLen).any((x) => x != 0xa5)) {
        return 'SLACK-TOUCHED';
      }
      if (validated.encodedRequestLen > 0) {
        final short = Uint8List.fromList(
          List.filled(validated.encodedRequestLen - 1, 0x5a),
        );
        try {
          encodeUnsignedX509OcspRequest(validated, short);
          return 'SHORT-ACCEPTED';
        } on X509OcspRequestError catch (e) {
          if (e.kind != X509OcspRequestErrorKind.outputTooSmall) {
            return 'MODEL-MISMATCH';
          }
        }
        if (short.any((x) => x != 0x5a)) {
          return 'SHORT-TOUCHED';
        }
      }
      return 'ok:${first.encoded.length}';
    } finally {
      j = mark;
    }
  }

  try {
    final a = run();
    final b2 = run();
    if (a != b2) {
      return const OutcomeCrash('nondeterministic', ['run']);
    }
    if (a == 'MODEL-MISMATCH' ||
        a == 'SLACK-TOUCHED' ||
        a == 'SHORT-ACCEPTED' ||
        a == 'SHORT-TOUCHED') {
      return const OutcomeCrash('model-mismatch', ['model']);
    }
    return const OutcomePass();
  } on X509OcspRequestError {
    return const OutcomePass();
  }
}

Uint8List _validCertId() {
  final contents = [
    0x30,
    0x09,
    0x06,
    0x05,
    0x2b,
    0x0e,
    0x03,
    0x02,
    0x1a,
    0x05,
    0x00,
    0x04,
    0x02,
    0xaa,
    0xbb,
    0x04,
    0x02,
    0xcc,
    0xdd,
    0x02,
    0x01,
    0x7f,
  ];
  return Uint8List.fromList([0x30, contents.length, ...contents]);
}

bool _bytesEqual(List<int> a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

void main() {
  group('fuzz', () {
    test('hostile blobs stay in declared channels', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([0x30, 0x03, 0x02, 0x01, 0x7f]),
          Uint8List.fromList(_validCertId()),
          Uint8List.fromList([0x30, 0x82, 0x01, 0x00]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(19907)),
        _target,
      );
      expect(
        report.crashes,
        isEmpty,
        reason: 'crashes: ${report.crashes.map((c) => c.signature).join(',')}',
      );
      expect(report.totalEdges, greaterThan(0));
    });
  });
}
