/// Fuzz campaign for `coding_adventures_x509_revocation_policy`,
/// using the in-lane `fuzz` package: hostile bytes choose
/// statuses, endpoint presence, and days, and the model
/// asserts evaluation only ever throws
/// [X509RevocationPolicyError], stays deterministic, and keeps
/// accepted intervals ordered. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_revocation_policy/x509_revocation_policy.dart';
import 'package:coding_adventures_x509_time/x509_time.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

String _two(int v) => v.toString().padLeft(2, '0');

X509Time _day(int day, int slot) {
  final decoder = Asn1Decoder();
  final root = decoder.decodeExact(Uint8List.fromList(
      [0x17, 13, ...'24${_two(10)}${_two(day)}0000${_two(slot)}Z'.codeUnits]));
  return decodeX509Time(root);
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
    final status = X509RevocationStatus.values[b() % 3];
    final hasThis = b().isEven;
    final hasNext = b().isEven;
    final thisDay = 1 + (b() % 28);
    final nextDay = 1 + (b() % 28);
    final observedDay = 1 + (b() % 28);
    final slot = b() % 60;
    final missing = b() % 8 == 0;
    cov.recordEdge(32 + (b() % 32));

    String run() {
      final observation = missing
          ? null
          : X509RevocationObservation(
              status,
              hasThis ? _day(thisDay, slot) : null,
              hasNext ? _day(nextDay, slot) : null,
            );
      try {
        final accepted = evaluateX509RevocationObservation(
            observation, _day(observedDay, slot));
        final kept = accepted.observation;
        if (kept.status != X509RevocationStatus.good ||
            kept.thisUpdate == null ||
            kept.nextUpdate == null ||
            kept.nextUpdate!.compareFields(kept.thisUpdate!) < 0 ||
            accepted.observationTime.compareFields(kept.thisUpdate!) < 0 ||
            accepted.observationTime.compareFields(kept.nextUpdate!) > 0) {
          throw StateError('acceptance drift');
        }
        return 'ok:$accepted';
      } on X509RevocationPolicyError catch (e) {
        return 'err:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-evaluate', ['determinism']);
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
      Uint8List.fromList([0, 1, 1, 1, 2, 15, 0, 1]),
      Uint8List.fromList([1, 1, 1, 1, 2, 15, 0, 1]),
      Uint8List.fromList([0, 0, 1, 1, 2, 15, 0, 1]),
      Uint8List.fromList([0, 1, 1, 2, 1, 15, 0, 1]),
      Uint8List.fromList(List<int>.generate(16, (i) => i * 3)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1256); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1256)),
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
