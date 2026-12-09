/// Fuzz campaign for `coding_adventures_x509_subject_alt_name`,
/// using the in-lane `fuzz` package: hostile bytes choose whole
/// extensions, and the model asserts decoding only ever throws
/// [SubjectAltNameError] (past framing layers), stays
/// deterministic, and keeps counts consistent. Fixed seed, so
/// the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_subject_alt_name/x509_subject_alt_name.dart';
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
    final mode = b() % 3;
    late final Uint8List encoded;
    if (mode == 0) {
      final len = b() % 96;
      encoded = Uint8List.fromList([for (var i = 0; i < len; i++) b()]);
    } else {
      // Extension-shaped: a SAN OID plus hostile payload bytes.
      final payloadLen = b() % 80;
      final payload =
          Uint8List.fromList([for (var i = 0; i < payloadLen; i++) b()]);
      final fields = <int>[
        0x06,
        0x03,
        0x55,
        0x1d,
        0x11,
        0x04,
        payload.length,
        ...payload,
      ];
      encoded = Uint8List.fromList([0x30, fields.length, ...fields]);
    }
    cov.recordEdge(32 + (encoded.length % 32));

    String run() {
      final decoder = Asn1Decoder();
      try {
        final root = decoder.decodeExact(encoded);
        try {
          final generic = decodeX509Extension(decoder, root);
          try {
            final decoded = decodeSubjectAltName(decoder, generic);
            if (decoded.length !=
                    decoded.dnsNames.length +
                        decoded.ipAddresses.length +
                        decoded.opaqueNames ||
                decoded.isEmpty != (decoded.length == 0)) {
              throw StateError('count drift');
            }
            for (final address in decoded.ipAddresses) {
              if (address.octets.length != 4 && address.octets.length != 16) {
                throw StateError('address drift');
              }
              if (address.isV4 == address.isV6) {
                throw StateError('family drift');
              }
            }
            return 'ok:$decoded:${decoded.dnsNames}:'
                '${[for (final a in decoded.ipAddresses) a.octets]}';
          } on SubjectAltNameError catch (e) {
            return 'err:$e';
          }
        } on X509ExtensionError catch (e) {
          return 'ext:$e';
        }
      } on Asn1Exception catch (e) {
        return 'root:${e.kind}:${e.offset}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    return const OutcomePass();
  } on StateError catch (e) {
    return OutcomeCrash(e.message, ['model']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([
        0x30, 0x16, 0x06, 0x03, 0x55, 0x1d, 0x11, 0x04, 0x0f, 0x30, 0x0d,
        0x82, 0x0b, ...'api.example'.codeUnits, //
      ]),
      Uint8List.fromList([
        0x30, 0x0e, 0x06, 0x03, 0x55, 0x1d, 0x11, 0x04, 0x07, 0x30, 0x05,
        0x87, 0x03, 192, 0, 2, //
      ]),
      Uint8List.fromList(List<int>.filled(32, 0x30)),
      Uint8List.fromList(List<int>.generate(48, (i) => 0x80 + (i % 16))),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1226); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1226)),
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
