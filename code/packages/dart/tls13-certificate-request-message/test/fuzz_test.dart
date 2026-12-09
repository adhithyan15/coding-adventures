/// Fuzz campaign for
/// `coding_adventures_tls13_certificate_request_message`,
/// using the in-lane `fuzz` package: hostile bytes become
/// bodies with hostile limits, and the model asserts only
/// [CertificateRequestError] ever escapes, verdicts stay
/// deterministic, and accepted requests borrow the input.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_certificate_request_message/tls13_certificate_request_message.dart';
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
    // Shapes cluster on valid frames with hostile outliers.
    final out = <int>[b() % 6 == 0 ? b() : b() % 8];
    final tail = b() % 40;
    for (var i = 0; i < tail; i++) {
      out.add(b());
    }
    // Sometimes splice a valid extension block after the context.
    if (b() % 2 == 0 && out.length > 1) {
      final block = <int>[0, 4, 0, 1, 0, 0];
      out.addAll(block);
    }
    final body = Uint8List.fromList(out);
    cov.recordEdge(32 + (body.length % 32));
    final maxContext = [0, 1, 3, 8, 255, 256][b() % 6];
    final maxPayload = [0, 8, 64, 65535][b() % 4];
    final maxCount = [1, 2, 8, 64][b() % 4];

    String run() {
      try {
        final limits = CertificateRequestLimits(
          maxContext,
          ExtensionBlockLimits(maxPayload, maxCount),
        );
        final request = decodeCertificateRequest(body, limits);
        return 'ok:${request.context.length}:${request.extensions.length}';
      } on CertificateRequestError catch (e) {
        return 'err:$e';
      } on ExtensionBlockError catch (e) {
        // Limit construction delegates to the dependency.
        return 'lim:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a.startsWith('ok:')) {
      final request = decodeCertificateRequest(
        body,
        CertificateRequestLimits(
          maxContext,
          ExtensionBlockLimits(maxPayload, maxCount),
        ),
      );
      if (!identical(request.encodedBody, body)) {
        return OutcomeCrash('body-not-borrowed', ['model']);
      }
      if (request.extensions.isEmpty) {
        return OutcomeCrash('empty-extensions-accepted', ['model']);
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList([0, 0, 8, 0, 13, 0, 4, 0, 2, 4, 3]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1406); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1406)),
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
