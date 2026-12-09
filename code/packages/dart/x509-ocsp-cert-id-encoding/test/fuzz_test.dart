/// Fuzz campaign for `coding_adventures_x509_ocsp_cert_id_encoding`
/// over the in-lane `fuzz` package: hostile inputs must only
/// fail in the declared channel ([X509OcspCertIdEncodingError]),
/// successes must encode byte-exactly, and runs must be
/// deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_ocsp_cert_id_encoding/x509_ocsp_cert_id_encoding.dart';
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

  Uint8List blob(int maxLen) {
    // Structured DER-ish blobs plus raw hostile bytes.
    if (b() % 3 == 0) {
      const seeds = [
        [0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00],
        [0x02, 0x01, 0x01],
        [0x30, 0x00],
        [0x05, 0x00],
      ];
      final base = Uint8List.fromList(seeds[b() % seeds.length]);
      final edits = b() % 3;
      for (var i = 0; i < edits; i++) {
        base[b() % base.length] = b();
      }
      return base;
    }
    final len = b() % (maxLen + 1);
    return Uint8List.fromList([for (var i = 0; i < len; i++) b()]);
  }

  String run() {
    final mark = j;
    j = 0;
    try {
      final alg = blob(24);
      final name = blob(40);
      final key = blob(40);
      final ser = blob(12);
      cov.recordEdge(32 + ((alg.length + ser.length) % 16));
      final ValidatedX509OcspCertIdFields fields;
      try {
        fields = validateX509OcspCertIdFields(
          alg,
          name,
          key,
          ser,
          Asn1Limits(),
        );
      } on X509OcspCertIdEncodingError catch (e) {
        return 'refuse:${e.kind.debugName}';
      }
      final exact = Uint8List(fields.encodedLen);
      final first = encodeX509OcspCertId(fields, exact);
      final roomy = Uint8List.fromList([
        ...List.filled(fields.encodedLen, 0),
        0xa5,
        0xa5,
      ]);
      final second = encodeX509OcspCertId(fields, roomy);
      if (!_bytesEqual(first.encoded, second.encoded)) {
        return 'MODEL-MISMATCH';
      }
      if (roomy.sublist(fields.encodedLen).any((x) => x != 0xa5)) {
        return 'SLACK-TOUCHED';
      }
      if (fields.encodedLen > 0) {
        final short = Uint8List.fromList(
          List.filled(fields.encodedLen - 1, 0x5a),
        );
        try {
          encodeX509OcspCertId(fields, short);
          return 'SHORT-ACCEPTED';
        } on X509OcspCertIdEncodingError catch (e) {
          if (e.kind != X509OcspCertIdEncodingErrorKind.outputTooSmall) {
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
  } on X509OcspCertIdEncodingError {
    return const OutcomePass();
  }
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
    test('hostile inputs stay in declared channels', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([0x30, 0x09, 0x06, 0x05, 0x2b]),
          Uint8List.fromList([0x02, 0x01, 0x01, 0x30, 0x00]),
          Uint8List.fromList(List.filled(16, 0x30)),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(20007)),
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
