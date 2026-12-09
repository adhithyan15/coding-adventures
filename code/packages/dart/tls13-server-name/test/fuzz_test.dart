/// Fuzz campaign for `coding_adventures_tls13_server_name`,
/// using the in-lane `fuzz` package: hostile bytes frame client
/// extension data, and the model asserts decoding only ever
/// throws [ServerNameError], stays deterministic, and
/// re-encodes accepted names exactly. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_server_name/tls13_server_name.dart';
import 'package:test/test.dart';

Object _run(Uint8List input) {
  try {
    return TlsServerName.decodeClientHello(input);
  } on ServerNameError catch (e) {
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
    cov.recordEdge(a is TlsServerName ? 80 : 81);
    final b = _run(input);
    if (a != b) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a is TlsServerName) {
      // Accepted names re-encode to their exact input bytes, and
      // short outputs fail cleanly.
      final output = Uint8List(a.encodedLength);
      final written = a.encodeClientHello(output);
      if (written != input.length) {
        return OutcomeCrash('bad-length', ['decode']);
      }
      for (var index = 0; index < written; index++) {
        if (output[index] != input[index]) {
          return OutcomeCrash('bad-bytes', ['decode']);
        }
      }
      try {
        a.encodeClientHello(Uint8List(a.encodedLength - 1));
        return OutcomeCrash('short-accepted', ['decode']);
      } on OutputTooSmall {
        // Expected.
      }
      // Acknowledgements accept only the empty value.
      try {
        a.validateServerAcknowledgement(Uint8List.fromList([0]));
        return OutcomeCrash('ack-accepted', ['decode']);
      } on MalformedServerAcknowledgement {
        // Expected.
      }
      a.validateServerAcknowledgement(Uint8List(0));
    } else if (a is ServerNameError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on ServerNameError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(
          [0x00, 0x0e, 0x00, 0x00, 0x0b, ...'api.example'.codeUnits]),
      Uint8List.fromList([0x00, 0x03, 0x00, 0x00, 0x00]),
      Uint8List.fromList([0x00, 0x04, 0x01, 0x00, 0x01, 0x61]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0x41)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 700); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(700)),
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
