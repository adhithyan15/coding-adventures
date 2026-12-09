/// Fuzz campaign for `coding_adventures_x509_rsa_public_key`,
/// using the in-lane `fuzz` package: hostile bytes become DER
/// inputs with hostile policies, and the model asserts only
/// the documented errors ever escape, verdicts stay
/// deterministic, and accepted keys carry consistent
/// evidence. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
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
    // Shapes cluster on RSA SPKI frames with hostile outliers.
    final out = <int>[0x30];
    final body = <int>[];
    final tail = b() % 64;
    for (var i = 0; i < tail; i++) {
      final pick = b() % 10;
      if (pick < 4) {
        body.add(b());
      } else if (pick < 6) {
        body.addAll([0x02, b() % 9]);
      } else if (pick < 8) {
        body.addAll([0x06, 9, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01]);
      } else {
        body.addAll([0x03, b() % 12, 0x00]);
      }
    }
    final length =
        body.length < 128 || b() % 2 == 0 ? body.length % 128 : body.length;
    if (length < 128) {
      out.add(length);
    } else {
      out.addAll([0x81, length & 0xff]);
    }
    out.addAll(body.sublist(
      0,
      length < body.length ? length : body.length,
    ));
    final encoded = Uint8List.fromList(out);
    cov.recordEdge(32 + (encoded.length % 32));
    final minimum = [0, 1, 8, 2048][b() % 4];
    final maximum = [8, 2048, 4096, 8192][b() % 4];
    final exponentCount = b() % 3;
    final exponents = [
      for (var i = 0; i < exponentCount; i++)
        BigInt.from([3, 17, 65537, 1, 4][b() % 5])
    ];
    cov.recordEdge(64 + (exponents.length % 4));

    String run() {
      try {
        final policy = RsaPublicKeyPolicy(minimum, maximum, exponents);
        final outer = Asn1Decoder();
        final value = validateRsaPublicKey(
          decodeX509SubjectPublicKeyInfo(
            outer,
            outer.decodeExact(encoded),
          ),
          policy,
          Asn1Limits(),
        );
        return 'ok:${value.modulusBits}:${value.publicExponent}';
      } on RsaPublicKeyPolicyDefinitionError catch (e) {
        return 'pol:$e';
      } on RsaPublicKeyError catch (e) {
        return 'err:$e';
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
      return OutcomeCrash('flaky-validate', ['determinism']);
    }
    if (a.startsWith('ok:')) {
      // Accepted evidence is self-consistent: odd modulus,
      // matching bit length, listed odd exponent.
      final policy = RsaPublicKeyPolicy(minimum, maximum, exponents);
      final outer = Asn1Decoder();
      final value = validateRsaPublicKey(
        decodeX509SubjectPublicKeyInfo(
          outer,
          outer.decodeExact(encoded),
        ),
        policy,
        Asn1Limits(),
      );
      if (value.modulus.isEmpty ||
          value.modulus.last.isEven ||
          value.publicExponent.isEven ||
          !exponents.contains(value.publicExponent)) {
        return OutcomeCrash('evidence-drift', ['model']);
      }
      var bits = (value.modulus.length - 1) * 8;
      var top = value.modulus.first;
      while (top > 0) {
        bits++;
        top >>= 1;
      }
      if (bits != value.modulusBits) {
        return OutcomeCrash('bit-length-drift', ['model']);
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x30, 0]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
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
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1456); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1456)),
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
