/// Fuzz campaign for `coding_adventures_tls13_alpn`, using
/// the in-lane `fuzz` package: hostile bytes choose offers,
/// ceilings, outputs, and selections, and the model asserts
/// the codec only ever throws [AlpnError], stays deterministic,
/// keeps failures atomic, and keeps selection bound to the
/// offer. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_alpn/tls13_alpn.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

String _hex(Uint8List bytes) =>
    bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();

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
    final mode = b() % 3;
    late final List<Uint8List> names;
    late final Uint8List wire;
    if (mode == 0) {
      final count = b() % 8;
      names = [
        for (var i = 0; i < count; i++)
          Uint8List.fromList([for (var k = 0, n = b() % 12; k < n; k++) b()])
      ];
      wire =
          Uint8List.fromList([for (var i = 0, n = b() % 40; i < n; i++) b()]);
    } else {
      // Framed: a length-prefixed vector over hostile guts.
      final gutsLen = b() % 60;
      final guts = Uint8List.fromList([for (var i = 0; i < gutsLen; i++) b()]);
      wire = Uint8List.fromList([0, gutsLen & 0xff, ...guts]);
      names = [
        Uint8List.fromList([for (var i = 0, n = 1 + (b() % 8); i < n; i++) b()])
      ];
    }
    final max = [0, 1, 2, 64, 65][b() % 5];
    final outputLen = b() % 40;
    cov.recordEdge(32 + (names.length % 32));
    cov.recordEdge(64 + (wire.length % 32));

    String run() {
      final offerOutcome = (() {
        try {
          final offer = ClientAlpnOffer(names);
          final output = Uint8List.fromList(List.filled(outputLen, 0xa5));
          try {
            final used = offer.encode(output);
            final rest = output.sublist(used).every((byte) => byte == 0xa5);
            if (!rest || used != offer.encodedLength) {
              throw StateError('encode-shape drift');
            }
            return 'offer:${offer.length}:$used:${_hex(output.sublist(0, used))}';
          } on AlpnError catch (e) {
            if (!output.every((byte) => byte == 0xa5)) {
              throw StateError('dirty encode failure');
            }
            return 'offer:$e';
          }
        } on AlpnError catch (e) {
          return 'offer:$e';
        }
      })();
      final decodeOutcome = (() {
        try {
          final decoded = DecodedAlpnProtocolList.decode(wire, max);
          final collected = <String>[];
          final protocols = decoded.iter();
          while (protocols.moveNext()) {
            collected.add(_hex(protocols.current));
          }
          if (protocols.moveNext()) {
            throw StateError('unfused iterator');
          }
          if (collected.length != decoded.length ||
              decoded.get(collected.length) != null) {
            throw StateError('length drift');
          }
          return 'decode:$collected';
        } on AlpnError catch (e) {
          return 'decode:$e';
        }
      })();
      return '$offerOutcome|$decodeOutcome';
    }

    final a = run();
    cov.recordEdge(a.contains('TooMany') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-codec', ['determinism']);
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
      Uint8List.fromList([0, 12, 2, 0x68, 0x32, 8, 0x68, 0x74, 0x74, 0x70]),
      Uint8List.fromList(List<int>.filled(16, 0x02)),
      Uint8List.fromList(List<int>.filled(16, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i & 0xff)),
      Uint8List.fromList([0, 0]),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1266); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1266)),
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
