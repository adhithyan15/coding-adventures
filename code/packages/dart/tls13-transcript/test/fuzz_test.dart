/// Fuzz campaign for `coding_adventures_tls13_transcript`,
/// using the in-lane `fuzz` package: hostile bytes drive
/// policy construction, pending updates, selection, selected
/// updates, snapshots, and retry rewrites. The model asserts
/// only the documented errors ever escape and verdicts stay
/// deterministic. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

const _suites = [
  CipherSuite.tlsAes128GcmSha256,
  CipherSuite.tlsAes256GcmSha384,
  CipherSuite.tlsChacha20Poly1305Sha256,
];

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
    final limit = [0, 1, 3, 16, 64, 255][b() % 6];
    final opCount = 1 + (b() % 5);
    final ops = [
      for (var i = 0; i < opCount; i++) (b() % 4, b() % 24, b()),
    ];
    final suite = _suites[b() % _suites.length];
    cov.recordEdge(32 + opCount + (limit % 7));

    String run() {
      try {
        final pending = PendingTls13Transcript(TranscriptPolicy(limit));
        SelectedTls13Transcript? selected;
        final trace = StringBuffer();
        for (final (op, length, fill) in ops) {
          final bytes = Uint8List.fromList(
            List<int>.generate(length, (i) => (fill + i) & 0xff),
          );
          if (selected == null) {
            if (op == 0) {
              pending.update(bytes);
              trace.write('u${pending.observedBytes},');
            } else {
              final entry = CipherSuitePolicyEntry(suite, BigInt.from(1024));
              final authorized = CipherSuitePolicy([entry]).select(
                suite.wireId,
              );
              selected = pending.select(authorized);
              trace.write('s,');
            }
          } else {
            if (op == 0) {
              selected.update(bytes);
              trace.write('u${selected.observedBytes},');
            } else if (op == 1) {
              trace.write('h${selected.snapshot().asBytes().length},');
            } else if (op == 2) {
              selected.applyHelloRetryRequest();
              trace.write('r,');
            } else {
              // Re-select the consumed pending state: loud misuse.
              try {
                pending.select(
                  CipherSuitePolicy([
                    CipherSuitePolicyEntry(suite, BigInt.from(1024)),
                  ]).select(suite.wireId),
                );
                return 'model:reselect-succeeded';
              } on StateError {
                trace.write('X,');
              }
            }
          }
        }
        return 'ok:$trace';
      } on TranscriptError catch (e) {
        return 'err:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('err:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-transcript', ['determinism']);
    }
    if (a.startsWith('model:')) {
      return OutcomeCrash(a, ['model']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([3, 0, 1, 2, 3]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
      Uint8List.fromList([5, 1, 2, 3, 4, 5, 6, 7, 8]),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1566); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1566)),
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
