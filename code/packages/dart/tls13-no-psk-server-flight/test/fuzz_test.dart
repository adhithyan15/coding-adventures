/// Fuzz campaign for
/// `coding_adventures_tls13_no_psk_server_flight`, using the
/// in-lane `fuzz` package: hostile bytes become received
/// type sequences. The model asserts only the documented
/// errors ever escape, verdicts stay deterministic, and
/// completion stays terminal. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:coding_adventures_tls13_no_psk_server_flight/tls13_no_psk_server_flight.dart';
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
    final length = b() % 13;
    final sequence = [
      for (var i = 0; i < length; i++)
        Tls13HandshakeType.values[b() % Tls13HandshakeType.values.length]
    ];
    cov.recordEdge(32 + length);

    String run() {
      final flight = NoPskServerFlight();
      final trace = StringBuffer();
      try {
        for (final received in sequence) {
          final next = flight.accept(received);
          trace.write('${next.debugName},');
        }
        return 'ok:${flight.state.debugName}:'
            '${flight.clientAuthenticationRequested}:$trace';
      } on ServerFlightError catch (e) {
        return 'err:${e.kind.debugName}:${flight.state.debugName}:'
            '${flight.clientAuthenticationRequested}:$trace';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-flight', ['determinism']);
    }
    if (a.startsWith('ok:') && a.contains(':Complete:')) {
      // Completion stays terminal: one more accept of every
      // type reports AlreadyComplete without mutation.
      for (final received in Tls13HandshakeType.values) {
        final flight = NoPskServerFlight();
        for (final step in sequence) {
          flight.accept(step);
        }
        try {
          flight.accept(received);
          return OutcomeCrash('terminality-drift', ['model']);
        } on ServerFlightError catch (error) {
          if (error.kind != ServerFlightErrorKind.alreadyComplete ||
              flight.state != ServerFlightState.complete) {
            return OutcomeCrash('terminality-drift', ['model']);
          }
        }
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([4, 0, 1, 2, 3]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
      Uint8List.fromList([5, 4, 6, 5, 7, 8, 9]),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1546); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1546)),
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
