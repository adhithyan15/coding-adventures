/// Fuzz campaign for
/// `coding_adventures_tls13_server_hello_message` over the
/// in-lane `fuzz` package: hostile bodies must only fail in
/// the declared channel (raw dependency errors never escape)
/// and must be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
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
        ...List<int>.filled(32, 0x5a),
        2,
        0xaa,
        0xbb,
        0x13,
        0x01,
        0,
        0,
        6,
        0,
        43,
        0,
        2,
        0x03,
        0x04,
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
    final maxMessage = 46 + (b() % 200);
    final extBytes = 6 + (b() % 120);
    final extCount = 1 + (b() % 8);

    String run() {
      try {
        final decoded = decodeTls13ServerHello(
          body,
          Tls13ServerHelloLimits(maxMessage, extBytes, extCount),
        );
        // Touch every accessor so view and classifier bugs
        // crash loudly instead of hiding.
        var checksum = decoded.encoded.length;
        checksum += decoded.random.length + decoded.sessionIdEcho.length;
        checksum += decoded.cipherSuite.wireValue;
        checksum += decoded.extensions.length;
        checksum += decoded.kind.index;
        return 'ok:$checksum';
      } on Tls13ServerHelloError catch (e) {
        return 'server:${e.debugName}';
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
    // wraps every cause in `InvalidExtensions`.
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
      Uint8List.fromList(List<int>.filled(40, 0x03)),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1616); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1616)),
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
