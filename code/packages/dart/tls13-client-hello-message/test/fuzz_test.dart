/// Fuzz campaign for
/// `coding_adventures_tls13_client_hello_message` over the
/// in-lane `fuzz` package: hostile bodies must only fail in
/// the declared channel (raw dependency errors never escape)
/// and must be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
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
    // Mostly a mutated valid seed; sometimes raw hostile bytes.
    final Uint8List body;
    if (b() % 4 == 0) {
      body = input;
    } else {
      final seed = [
        0x03,
        0x03,
        ...List<int>.filled(32, 0x11),
        0,
        0,
        4,
        0x13,
        0x01,
        0x7a,
        0x7a,
        1,
        0,
        0,
        8,
        0,
        43,
        0,
        4,
        0x03,
        0x04,
        0x03,
        0x03,
      ];
      final picks = b() % (seed.length + 1);
      for (var i = 0; i < picks; i++) {
        seed[b() % seed.length] = b();
      }
      if (b() % 3 == 0 && seed.isNotEmpty) {
        seed.removeRange(b() % seed.length, seed.length);
      }
      body = Uint8List.fromList(seed);
    }
    final maxSuites = 1 + (b() % 8);
    final extBytes = 8 * (b() % 9);
    final extCount = 1 + (b() % 8);

    String run() {
      try {
        final message = decodeClientHello(
          body,
          ClientHelloLimits(
            maxSuites,
            ExtensionBlockLimits(extBytes, extCount),
          ),
        );
        // Touch every accessor so iterator and view bugs
        // crash loudly instead of hiding.
        var checksum = message.cipherSuiteCount;
        checksum += message.cipherSuites.fold(0, (a, s) => a + s);
        checksum += message.random.length + message.legacySessionId.length;
        checksum += message.extensions.length;
        return 'ok:$checksum';
      } on ClientHelloError catch (e) {
        return 'client:${e.debugName}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    // The dependency error must never escape raw: the lane
    // wraps every cause in `ClientHelloError.extensions`.
    return const OutcomePass();
  } on ExtensionBlockError catch (e) {
    return OutcomeCrash('raw-dep-error:${e.name}', ['wrapping']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x03, 0x03]),
      Uint8List.fromList(List<int>.filled(35, 0x03)),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1606); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1606)),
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
