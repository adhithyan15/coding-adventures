/// Fuzz campaign for `coding_adventures_x509_name`, using the
/// in-lane `fuzz` package: hostile bytes choose whole names,
/// and the model asserts decoding only ever throws
/// [X509NameError] (past root framing), stays deterministic,
/// keeps accessors total, and keeps equality consistent. Fixed
/// seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_name/x509_name.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

String _shape(X509Name name) {
  final rdns = <String>[];
  for (final rdn in name.rdns()) {
    rdns.add('${[
      for (final a in rdn.iter())
        '${a.attributeType.encoded}:${a.value.encoded}'
    ]}');
  }
  return '${name.rdnCount}:${name.attributeCount}:$rdns';
}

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
      // Sequence-shaped: set-ish members over hostile bytes.
      final count = b() % 5;
      final body = <int>[];
      for (var m = 0; m < count; m++) {
        final tag = [0x31, 0x30, 0x06][b() % 3];
        final len = b() % 30;
        body.add(tag);
        body.add(len);
        for (var i = 0; i < len; i++) {
          body.add(b());
        }
      }
      final contents = Uint8List.fromList(body);
      encoded = Uint8List.fromList([0x30, contents.length, ...contents]);
    }
    cov.recordEdge(32 + (encoded.length % 32));

    String run() {
      final decoder = Asn1Decoder();
      try {
        final root = decoder.decodeExact(encoded);
        try {
          final name = decodeX509Name(decoder, root);
          // Accessors agree with the collected shape.
          var attributes = 0;
          for (var i = 0; i < name.rdnCount; i++) {
            final rdn = name.getRdn(i)!;
            attributes += rdn.length;
            for (var k = 0; k < rdn.length; k++) {
              if (rdn.get(k) == null) {
                throw StateError('accessor drift');
              }
            }
            if (rdn.get(rdn.length) != null || rdn.get(-1) != null) {
              throw StateError('domain drift');
            }
          }
          if (attributes != name.attributeCount ||
              name.getRdn(name.rdnCount) != null ||
              name.getRdn(-1) != null ||
              name.isEmpty != (name.rdnCount == 0)) {
            throw StateError('length drift');
          }
          final again =
              decodeX509Name(Asn1Decoder(), Asn1Decoder().decodeExact(encoded));
          if (again != name || again.hashCode != name.hashCode) {
            throw StateError('equality drift');
          }
          return 'ok:${_shape(name)}';
        } on X509NameError catch (e) {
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
      Uint8List.fromList([0x30, 0x00]),
      Uint8List.fromList([
        0x30, 0x0f, 0x31, 0x0d, 0x30, 0x0b, 0x06, 0x03, 0x55, 0x04, 0x03,
        0x0c, 0x01, 0x41, //
      ]),
      Uint8List.fromList(List<int>.filled(32, 0x30)),
      Uint8List.fromList(List<int>.generate(48, (i) => 0x30 + (i % 8))),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1216); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1216)),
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
