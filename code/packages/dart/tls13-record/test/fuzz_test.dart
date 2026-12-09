/// Fuzz campaign for `coding_adventures_tls13_record` over
/// the in-lane `fuzz` package: hostile policies, fragments,
/// and capacities must only fail in declared channels and
/// must be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_record/tls13_record.dart';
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
    final mask = b() % 16;
    final allowed = [
      for (var i = 0; i < 4; i++)
        if ((mask >> i) & 1 == 1) TlsContentType.values[i],
    ];
    final maxFragment = b() % 40;
    final type = TlsContentType.values[b() % 4];
    final fragLength = b() % 40;
    final fragment =
        Uint8List.fromList([for (var i = 0; i < fragLength; i++) b()]);
    final capacity = b() % 48;
    final ciphertext = b() % 2 == 0;

    String run() {
      try {
        if (ciphertext) {
          final policy = Tls13CiphertextPolicy(maxFragment);
          final output = Uint8List(capacity);
          try {
            final length = encodeTls13Ciphertext(policy, fragment, output);
            final record = decodeTls13Ciphertext(
              policy,
              Uint8List.sublistView(output, 0, length),
            );
            return 'ok:${record.fragment.length}';
          } on RecordError catch (e) {
            return 'cipher:${e.kind.debugName}';
          }
        } else {
          final policy = Tls13PlaintextPolicy(allowed, maxFragment);
          final output = Uint8List(capacity);
          try {
            final length = encodeTls13Plaintext(
              policy,
              type,
              fragment,
              output,
            );
            final record = decodeTls13Plaintext(
              policy,
              Uint8List.sublistView(output, 0, length),
            );
            var checksum = record.fragment.length;
            checksum += record.contentType.index;
            checksum += record.legacyRecordVersion;
            return 'ok:$checksum';
          } on RecordError catch (e) {
            return 'plain:${e.kind.debugName}';
          }
        }
      } on RecordError catch (e) {
        return 'policy:${e.kind.debugName}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-record', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([22, 3, 3, 0, 1, 0]),
      Uint8List.fromList([23, 3, 3]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1706); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1706)),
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
