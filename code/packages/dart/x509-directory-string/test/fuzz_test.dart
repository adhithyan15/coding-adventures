/// Fuzz campaign for `coding_adventures_x509_directory_string`,
/// using the in-lane `fuzz` package: hostile bytes choose tags,
/// lengths, and string bodies, and the model asserts decoding
/// only ever throws [X509DirectoryStringError] (past element
/// framing), stays deterministic, keeps scalars valid, and
/// keeps comparison consistent. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_directory_string/x509_directory_string.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

bool _scalar(int v) => v < 0xd800 || (v >= 0xe000 && v <= 0x10ffff);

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
    final tag = [0x0c, 0x13, 0x14, 0x1c, 0x1e, 0x16][b() % 6];
    final bodyLen = b() % 48;
    final body = Uint8List.fromList([for (var i = 0; i < bodyLen; i++) b()]);
    cov.recordEdge(32 + (tag % 32));
    cov.recordEdge(64 + (bodyLen % 32));

    String run() {
      final decoder = Asn1Decoder();
      try {
        final encoded = Uint8List.fromList([tag, bodyLen, ...body]);
        final root = decoder.decodeExact(encoded);
        try {
          final value = decodeX509DirectoryString(root);
          final scalars = value.unicodeScalars();
          final shape = scalars?.toList();
          if (shape != null) {
            if (!shape.every(_scalar)) {
              throw StateError('scalar drift');
            }
            // Comparison is reflexive and encoding-blind on the
            // same value.
            if (!compareX509DirectoryStringsByScalar(value, value)) {
              throw StateError('reflexivity drift');
            }
          }
          return 'ok:${value.encoding}:$shape';
        } on X509DirectoryStringError catch (e) {
          return 'err:$e';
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
      Uint8List.fromList([0x0c, 5, 0x63, 0x61, 0x66, 0xc3, 0xa9]),
      Uint8List.fromList([0x13, 8, ...'Alpha 42'.codeUnits]),
      Uint8List.fromList([0x14, 2, 0x80, 0x41]),
      Uint8List.fromList([0x1c, 8, 0, 0, 0, 0x41, 0, 1, 0xf6, 0]),
      Uint8List.fromList([0x1e, 4, 0, 0x41, 0, 0xe9]),
      Uint8List.fromList([0x0c, 3, 0xef, 0xbb, 0xbf]),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1206); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1206)),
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
