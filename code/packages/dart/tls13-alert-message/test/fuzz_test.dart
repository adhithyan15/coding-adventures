/// Fuzz campaign for `coding_adventures_tls13_alert_message`,
/// using the in-lane `fuzz` package: hostile bytes frame alert
/// messages, and the model asserts decoding only ever throws
/// [AlertError], stays deterministic, and re-encodes encodable
/// alerts exactly. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_alert_message/tls13_alert_message.dart';
import 'package:test/test.dart';

Object _run(Uint8List input) {
  try {
    return decodeAlertMessage(input);
  } on AlertError catch (e) {
    return e;
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  cov.recordEdge(40 + input.length % 32);

  try {
    final a = _run(input);
    cov.recordEdge(a is ReceivedAlert ? 80 : 81);
    final b = _run(input);
    if (a != b) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a is ReceivedAlert) {
      // Accepted alerts re-encode exactly when the level rule
      // admits them (fatal always works for standard
      // descriptions).
      if (a.description.isStandard) {
        final output = Uint8List(alertMessageLength);
        final written =
            encodeAlertMessage(AlertLevel.fatal, a.description, output);
        if (written != alertMessageLength ||
            output[0] != AlertLevel.fatal.wireValue ||
            output[1] != a.description.wireValue) {
          return OutcomeCrash('bad-encode', ['decode']);
        }
        try {
          encodeAlertMessage(AlertLevel.fatal, a.description, Uint8List(1));
          return OutcomeCrash('short-accepted', ['decode']);
        } on AlertError catch (e) {
          if (e.kind is! OutputTooSmall) {
            return OutcomeCrash('bad-short-error', ['decode']);
          }
        }
      } else {
        try {
          encodeAlertMessage(AlertLevel.fatal, a.description, Uint8List(2));
          return OutcomeCrash('unknown-accepted', ['decode']);
        } on AlertError catch (e) {
          if (e.kind is! UnknownDescriptionForEncoding) {
            return OutcomeCrash('bad-unknown-error', ['decode']);
          }
        }
      }
    } else if (a is AlertError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on AlertError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([1, 0]),
      Uint8List.fromList([2, 50]),
      Uint8List.fromList([1]),
      Uint8List.fromList([1, 0, 0]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 703); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(703)),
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
