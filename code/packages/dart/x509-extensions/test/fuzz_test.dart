/// Fuzz campaign for `coding_adventures_x509_extensions`, using
/// the in-lane `fuzz` package: hostile bytes choose whole
/// extension sequences, and the model asserts decoding only
/// ever throws [X509ExtensionsError] (past root framing), stays
/// deterministic, keeps accessors total, and keeps equality
/// consistent with the decoded shape. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_extensions/x509_extensions.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

String _shape(X509Extensions list) {
  final entries = <String>[];
  for (final value in list.iter()) {
    entries.add('${value.extensionId.encoded}:${value.critical}:'
        '${value.extensionValue}');
  }
  return '${list.length}:$entries';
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
      // DER-ish: a sequence (maybe long-form) over hostile guts.
      final gutsLen = mode == 2 ? b() % 200 : b() % 90;
      final guts = Uint8List.fromList([for (var i = 0; i < gutsLen; i++) b()]);
      final long = gutsLen >= 128;
      encoded = Uint8List.fromList([
        0x30,
        if (long) ...[0x81, gutsLen],
        if (!long) gutsLen,
        ...guts,
      ]);
    }
    cov.recordEdge(32 + (encoded.length % 32));

    String run() {
      final decoder = Asn1Decoder();
      try {
        final root = decoder.decodeExact(encoded);
        try {
          final list = decodeX509Extensions(decoder, root);
          // Accessors agree with the collected shape.
          final values = list.iter().toList();
          if (values.length != list.length || list.isEmpty) {
            throw StateError('length drift');
          }
          for (var i = 0; i < values.length; i++) {
            if (!identical(list.get(i), values[i])) {
              throw StateError('accessor drift');
            }
          }
          if (list.get(values.length) != null || list.get(-1) != null) {
            throw StateError('domain drift');
          }
          // Equality is consistent with a fresh decode.
          final again = decodeX509Extensions(
              Asn1Decoder(), Asn1Decoder().decodeExact(encoded));
          if (again != list || again.hashCode != list.hashCode) {
            throw StateError('equality drift');
          }
          return 'ok:${_shape(list)}';
        } on X509ExtensionsError catch (e) {
          return 'err:$e';
        }
      } on Asn1Exception catch (e) {
        // Root framing belongs to the harness step, outside this
        // lane: any ASN.1 root failure is an allowed outcome.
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
        0x30,
        0x0b,
        0x30,
        0x09,
        0x06,
        0x03,
        0x55,
        0x1d,
        0x0f,
        0x04,
        0x02,
        0x05,
        0xa0
      ]),
      Uint8List.fromList(List<int>.filled(32, 0x30)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
      Uint8List.fromList([0x30, 0x81, 0x04, 0x06, 0x02, 0x55, 0x1d]),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1176); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1176)),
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
