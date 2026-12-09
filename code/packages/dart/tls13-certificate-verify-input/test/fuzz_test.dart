/// Fuzz campaign for
/// `coding_adventures_tls13_certificate_verify_input`,
/// using the in-lane `fuzz` package: hostile bytes drive
/// roles, algorithms, hash lengths, output lengths, and
/// fills. The model asserts only the documented errors ever
/// escape, verdicts stay deterministic, successful frames
/// carry the exact RFC layout, and extra capacity is never
/// touched. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_certificate_verify_input/tls13_certificate_verify_input.dart';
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
    final role = b() % 2 == 0
        ? CertificateVerifyRole.server
        : CertificateVerifyRole.client;
    final algorithm = b() % 2 == 0
        ? TranscriptHashAlgorithm.sha256
        : TranscriptHashAlgorithm.sha384;
    final hashLength = [31, 32, 33, 47, 48, 49, 64][b() % 7];
    final hash = Uint8List.fromList([for (var i = 0; i < hashLength; i++) b()]);
    final outputLength = [0, 129, 130, 131, 145, 146, 147, 160][b() % 8];
    final output = Uint8List.fromList(
      [for (var i = 0; i < outputLength; i++) 0xa5],
    );
    cov.recordEdge(32 + (hashLength % 32) + (outputLength % 5));

    String run() {
      try {
        final framed = buildCertificateVerifyInput(
          role,
          algorithm,
          Uint8List.fromList(hash),
          Uint8List.fromList(output),
        );
        return 'ok:$framed';
      } on InputError catch (e) {
        return 'err:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-build', ['determinism']);
    }
    if (a.startsWith('ok:')) {
      // Successful frames carry the exact RFC layout over a
      // pristine tail.
      final scratch = Uint8List.fromList(output);
      final framed = buildCertificateVerifyInput(
        role,
        algorithm,
        Uint8List.fromList(hash),
        scratch,
      );
      final bytes = framed.asBytes;
      if (bytes.length != algorithm.inputLength ||
          framed.role != role ||
          framed.transcriptHashAlgorithm != algorithm) {
        return OutcomeCrash('frame-drift', ['model']);
      }
      for (var i = 0; i < signaturePadLength; i++) {
        if (bytes[i] != 0x20) {
          return OutcomeCrash('pad-drift', ['model']);
        }
      }
      final context = role.context;
      for (var i = 0; i < context.length; i++) {
        if (bytes[signaturePadLength + i] != context[i]) {
          return OutcomeCrash('context-drift', ['model']);
        }
      }
      if (bytes[signaturePadLength + context.length] != 0) {
        return OutcomeCrash('separator-drift', ['model']);
      }
      for (var i = 0; i < hash.length; i++) {
        if (bytes[signaturePadLength + context.length + 1 + i] != hash[i]) {
          return OutcomeCrash('hash-drift', ['model']);
        }
      }
      for (var i = algorithm.inputLength; i < scratch.length; i++) {
        if (scratch[i] != 0xa5) {
          return OutcomeCrash('tail-drift', ['model']);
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
      Uint8List.fromList([0x00]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
      Uint8List.fromList(List<int>.filled(48, 0x42)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1516); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1516)),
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
