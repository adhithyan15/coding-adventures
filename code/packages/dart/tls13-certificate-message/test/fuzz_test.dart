/// Fuzz campaign for
/// `coding_adventures_tls13_certificate_message` over the
/// in-lane `fuzz` package: hostile bodies and ceilings must
/// only fail in declared channels and must be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_certificate_message/tls13_certificate_message.dart';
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
        2,
        0xaa,
        0xbb,
        0,
        0,
        8,
        0,
        0,
        2,
        0x30,
        0x01,
        0,
        1,
        0x05,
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
    int ceiling() => b() % 20;
    final limits = Tls13CertificateMessageLimits(
      4 + b() % 60,
      ceiling(),
      ceiling(),
      ceiling(),
      ceiling(),
      ceiling(),
    );

    String run() {
      try {
        final decoded = decodeTls13CertificateMessage(body, limits);
        // Touch every accessor so iterator and view bugs
        // crash loudly instead of hiding.
        var checksum = decoded.certificateCount;
        checksum += decoded.requestContext.length;
        for (final entry in decoded.entries) {
          checksum += entry.certificateData.length;
          checksum += entry.extensions.length;
          checksum += entry.encodedExtensions.length;
          checksum += entry.index;
        }
        return 'ok:$checksum';
      } on Tls13CertificateMessageError catch (e) {
        return 'cert:${e.debugName}@${e.offset}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0, 0, 0, 0]),
      Uint8List.fromList([2, 0xaa, 0xbb, 0, 0, 0]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1656); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1656)),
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
