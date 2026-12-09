/// Fuzz campaign for `coding_adventures_rsa_public_operation`,
/// using the in-lane `fuzz` package: hostile bytes mutate a
/// valid textbook key encoding with hostile signatures and
/// ceilings, and the model asserts only the documented
/// errors ever escape, verdicts stay deterministic, and
/// accepted recoveries keep modulus width and range. Fixed
/// seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_rsa_public_operation/rsa_public_operation.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

/// Textbook 3233/exponent-17 SPKI: `30 1b 30 0d 06 09 ... 05 00
/// 03 0a 00 30 07 02 02 0c a1 02 01 11`.
Uint8List _seedSpki() => Uint8List.fromList([
      0x30,
      0x1b,
      0x30,
      0x0d,
      0x06,
      0x09,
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
      0x0a,
      0x00,
      0x30,
      0x07,
      0x02,
      0x02,
      0x0c,
      0xa1,
      0x02,
      0x01,
      0x11,
    ]);

int _compareBytes(Uint8List a, Uint8List b) {
  for (var i = 0; i < a.length && i < b.length; i++) {
    if (a[i] != b[i]) {
      return a[i] < b[i] ? -1 : 1;
    }
  }
  return a.length.compareTo(b.length);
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
    // Mostly a mutated valid seed; sometimes a hostile frame.
    final Uint8List encoded;
    if (b() % 4 == 0) {
      final tail = b() % 24;
      encoded = Uint8List.fromList(
        [0x30, tail, for (var i = 0; i < tail; i++) b()],
      );
    } else {
      final seed = _seedSpki();
      final mutations = 1 + (b() % 4);
      for (var m = 0; m < mutations; m++) {
        seed[b() % seed.length] = b();
      }
      encoded = seed;
    }
    cov.recordEdge(32 + (encoded.length % 32));
    final ceiling = [0, 1, 2, 3, 512][b() % 5];
    final sigLength = b() % 5;
    final signature = Uint8List.fromList(
      [for (var i = 0; i < sigLength; i++) b()],
    );
    cov.recordEdge(64 + (sigLength % 5) + (ceiling == 0 ? 8 : 0));

    String run() {
      try {
        final outer = Asn1Decoder();
        final key = validateRsaPublicKey(
          decodeX509SubjectPublicKeyInfo(
            outer,
            outer.decodeExact(encoded),
          ),
          RsaPublicKeyPolicy(1, 8192, [
            BigInt.from(3),
            BigInt.from(17),
            BigInt.from(257),
            BigInt.from(65537),
          ]),
          Asn1Limits(),
        );
        final recovered = recoverEncodedMessage(
          key,
          signature,
          RsaPublicOperationLimits(ceiling),
        );
        return 'ok:${recovered.map((x) => x.toRadixString(16).padLeft(2, '0')).join()}';
      } on RsaPublicOperationLimitsError catch (e) {
        return 'lim:$e';
      } on RsaPublicOperationError catch (e) {
        return 'op:$e';
      } on RsaPublicKeyError catch (e) {
        return 'key:$e';
      } on X509SubjectPublicKeyInfoError catch (e) {
        return 'spki:$e';
      } on Asn1Exception catch (e) {
        return 'asn1:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-recover', ['determinism']);
    }
    if (a.startsWith('ok:')) {
      // Accepted recoveries keep the modulus width and stay
      // strictly below the modulus.
      final outer = Asn1Decoder();
      final key = validateRsaPublicKey(
        decodeX509SubjectPublicKeyInfo(
          outer,
          outer.decodeExact(encoded),
        ),
        RsaPublicKeyPolicy(1, 8192, [
          BigInt.from(3),
          BigInt.from(17),
          BigInt.from(257),
          BigInt.from(65537),
        ]),
        Asn1Limits(),
      );
      final recovered = recoverEncodedMessage(
        key,
        signature,
        RsaPublicOperationLimits(ceiling),
      );
      if (recovered.length != key.modulus.length ||
          _compareBytes(recovered, key.modulus) >= 0) {
        return OutcomeCrash('recovery-drift', ['model']);
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      _seedSpki(),
      Uint8List.fromList([0x30, 0]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1466); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1466)),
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
