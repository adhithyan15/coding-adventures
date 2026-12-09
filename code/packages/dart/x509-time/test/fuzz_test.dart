/// Fuzz campaign for `coding_adventures_x509_time`, using the
/// in-lane `fuzz` package: hostile bytes choose tags, lengths,
/// and time spellings, and the model asserts decoding only ever
/// throws [X509TimeError] (past element framing), stays
/// deterministic, and keeps valid fields in range. Fixed seed,
/// so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_time/x509_time.dart';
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
    final tag = switch (b() % 5) {
      0 => 0x17,
      1 => 0x18,
      2 => 0x16,
      3 => 0x37,
      _ => b(),
    };
    final bodyLen = b() % 24;
    final body = Uint8List.fromList([for (var i = 0; i < bodyLen; i++) b()]);
    final strict = b().isEven;
    cov.recordEdge(32 + (tag % 32));
    cov.recordEdge(64 + (bodyLen % 32));

    String run() {
      final decoder = Asn1Decoder();
      try {
        final encoded = Uint8List.fromList([tag, bodyLen, ...body]);
        final root = decoder.decodeExact(encoded);
        try {
          final time =
              strict ? decodeX509GeneralizedTime(root) : decodeX509Time(root);
          if (time.month < 1 ||
              time.month > 12 ||
              time.day < 1 ||
              time.day > 31 ||
              time.hour > 23 ||
              time.minute > 59 ||
              time.second > 59) {
            throw StateError('field drift');
          }
          if (time.compareFields(time) != 0) {
            throw StateError('reflexivity drift');
          }
          return 'ok:$time';
        } on X509TimeError catch (e) {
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
      Uint8List.fromList([0x17, 13, ...'500101000000Z'.codeUnits]),
      Uint8List.fromList([0x18, 15, ...'20500101000000Z'.codeUnits]),
      Uint8List.fromList([0x18, 15, ...'20261024115654Z'.codeUnits]),
      Uint8List.fromList(List<int>.filled(16, 0x30)),
      Uint8List.fromList(List<int>.generate(24, (i) => 0x30 + (i % 10))),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1186); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1186)),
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
