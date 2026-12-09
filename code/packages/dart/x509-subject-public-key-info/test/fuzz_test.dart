/// Fuzz campaign for
/// `coding_adventures_x509_subject_public_key_info`, using
/// the in-lane `fuzz` package: hostile bytes become DER
/// inputs, and the model asserts only the documented errors
/// ever escape, verdicts stay deterministic, and accepted
/// values re-expose their contents. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

bool _equal(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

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
    // Shapes cluster on SEQUENCE frames with hostile outliers.
    final out = <int>[];
    if (b() % 2 == 0) {
      out.addAll([0x30, b() % 40]);
    }
    final tail = b() % 48;
    for (var i = 0; i < tail; i++) {
      final pick = b() % 10;
      if (pick < 5) {
        out.add(b());
      } else if (pick < 7) {
        // Tag/length skeletons.
        out.addAll([0x06, b() % 10, 0x05, 0x00, 0x03, b() % 10]);
      } else {
        out.addAll([0x30, 0x80 + (b() % 4), b()]);
      }
    }
    final encoded = Uint8List.fromList(out);
    cov.recordEdge(32 + (encoded.length % 32));

    String run() {
      try {
        final decoder = Asn1Decoder();
        final value = decodeX509SubjectPublicKeyInfo(
          decoder,
          decoder.decodeExact(encoded),
        );
        return 'ok:${value.contents.length}:'
            '${value.subjectPublicKey.bitLength}';
      } on X509SubjectPublicKeyInfoError catch (e) {
        return 'err:$e';
      } on Asn1Exception catch (e) {
        return 'asn1:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a.startsWith('ok:')) {
      // Accepted values re-expose borrowed contents that
      // match the input slice.
      final decoder = Asn1Decoder();
      final value = decodeX509SubjectPublicKeyInfo(
        decoder,
        decoder.decodeExact(encoded),
      );
      final contents = Uint8List.sublistView(
        encoded,
        encoded.length - value.contents.length,
      );
      if (!_equal(value.contents, contents)) {
        return OutcomeCrash('contents-drift', ['model']);
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([
        0x30,
        18,
        0x30,
        13,
        0x06,
        9,
        0x2a,
        0x86,
        0x48,
        0x86,
        0xf7,
        0x0d,
        0x01,
        0x01,
        0x01,
        0x05,
        0x00,
        0x03,
        0x02,
        0x00,
        0xaa,
      ]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
      Uint8List.fromList([0x30, 0]),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1446); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1446)),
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
