/// Fuzz campaign for
/// `coding_adventures_tls13_handshake_reassembly`, using the
/// in-lane `fuzz` package: hostile bytes drive policy
/// construction, storage sizing, and fragment pushes. The
/// model asserts only the documented errors ever escape,
/// verdicts stay deterministic, and consumption never
/// exceeds the input. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:coding_adventures_tls13_handshake_reassembly/tls13_handshake_reassembly.dart';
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
    final allowCount = b() % 4;
    final allowed = [
      for (var i = 0; i < allowCount; i++)
        Tls13HandshakeType.values[b() % Tls13HandshakeType.values.length]
    ];
    final policyMax = [0, 3, 16, 255, 0xffffff, 0x1000000][b() % 6];
    final storageLength = b() % 40;
    final fragmentCount = 1 + (b() % 4);
    final fragments = [
      for (var f = 0; f < fragmentCount; f++)
        Uint8List.fromList(
          [for (var i = 0, n = b() % 20; i < n; i++) b()],
        ),
    ];
    cov.recordEdge(32 + storageLength + fragmentCount);

    String run() {
      try {
        final policy = Tls13HandshakePolicy(allowed, policyMax);
        final reassembler = Tls13HandshakeReassembler(
          policy,
          Uint8List(storageLength),
        );
        final trace = StringBuffer();
        for (final fragment in fragments) {
          final progress = reassembler.pushAuthenticatedRecordContent(
            Uint8List.fromList(fragment),
          );
          if (progress.consumed > fragment.length) {
            return 'model:overconsumed';
          }
          trace.write(
            '${progress.consumed}:${progress.isComplete ? 1 : 0},',
          );
        }
        return 'ok:$trace';
      } on ReassemblyError catch (e) {
        return 'err:$e';
      } on HandshakeError catch (e) {
        return 'pol:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('err:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-reassembly', ['determinism']);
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
      Uint8List.fromList([20, 0, 0, 3, 1, 2, 3]),
      Uint8List.fromList([0x30, 0]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1556); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1556)),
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
