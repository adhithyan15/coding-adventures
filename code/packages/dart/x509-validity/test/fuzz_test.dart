/// Fuzz campaign for `coding_adventures_x509_validity`, using
/// the in-lane `fuzz` package: hostile bytes choose whole
/// validity sequences, and the model asserts decoding only ever
/// throws [X509ValidityError] (past root framing), stays
/// deterministic, keeps classification total, and keeps
/// equality consistent. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_time/x509_time.dart' as time;
import 'package:coding_adventures_x509_validity/x509_validity.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

time.X509Time _observed() {
  final decoder = Asn1Decoder();
  return time.decodeX509Time(decoder.decodeExact(
      Uint8List.fromList([0x17, 13, ...'240601000000Z'.codeUnits])));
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
      final len = b() % 80;
      encoded = Uint8List.fromList([for (var i = 0; i < len; i++) b()]);
    } else {
      // Sequence-shaped: time-ish fields over hostile bytes.
      final count = 1 + (b() % 3);
      final fields = <int>[0x30];
      final body = <int>[];
      for (var f = 0; f < count; f++) {
        final tag = b().isEven ? 0x17 : 0x18;
        final len = 11 + (b() % 8);
        body.add(tag);
        body.add(len);
        for (var i = 0; i < len; i++) {
          final pick = b() % 100;
          body.add(pick < 75 ? 0x30 + (b() % 10) : b());
        }
      }
      fields.add(body.length);
      fields.addAll(body);
      encoded = Uint8List.fromList(fields);
    }
    cov.recordEdge(32 + (encoded.length % 32));

    String run() {
      final decoder = Asn1Decoder();
      try {
        final root = decoder.decodeExact(encoded);
        try {
          final list = decodeX509Validity(decoder, root);
          // The interval is ordered and classification is total.
          if (list.notAfter.compareFields(list.notBefore) < 0) {
            throw StateError('unordered interval');
          }
          final probe = list.classify(_observed());
          final endpoints =
              list.classify(list.notBefore) == X509ValidityStatus.valid &&
                  list.classify(list.notAfter) == X509ValidityStatus.valid;
          if (!endpoints) {
            throw StateError('endpoint drift');
          }
          final again = decodeX509Validity(
              Asn1Decoder(), Asn1Decoder().decodeExact(encoded));
          if (again != list || again.hashCode != list.hashCode) {
            throw StateError('equality drift');
          }
          return 'ok:$list:$probe';
        } on X509ValidityError catch (e) {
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
      Uint8List.fromList([
        0x30,
        30,
        0x17,
        13,
        ...'240101000000Z'.codeUnits,
        0x17,
        13,
        ...'250101000000Z'.codeUnits,
      ]),
      Uint8List.fromList([0x30, 0x00]),
      Uint8List.fromList(List<int>.filled(32, 0x30)),
      Uint8List.fromList(List<int>.generate(40, (i) => 0x30 + (i % 10))),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1196); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1196)),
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
