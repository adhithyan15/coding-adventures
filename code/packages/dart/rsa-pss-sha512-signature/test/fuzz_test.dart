/// Fuzz campaign for
/// `coding_adventures_rsa_pss_sha512_signature`, using the
/// in-lane `fuzz` package: hostile bytes mutate a valid tiny
/// key encoding (or supply hostile frames) with hostile
/// signatures, digests, scratch, and ceilings. The model
/// asserts only the documented errors ever escape, verdicts
/// stay deterministic, and the tiny key — whose 1-octet EM
/// sits below the 130-octet PSS minimum — never verifies.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_rsa_pss_sha512_signature/rsa_pss_sha512_signature.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

/// Textbook 0x01ff/exponent-3 SPKI: `30 1b 30 0d 06 09 ...
/// 05 00 03 0a 00 30 07 02 02 01 ff 02 01 03`.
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
      0x01,
      0xff,
      0x02,
      0x01,
      0x03,
    ]);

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
    // Mostly a mutated valid seed; sometimes a hostile frame
    // or a truncation.
    final Uint8List encoded;
    final shape = b() % 4;
    if (shape == 2) {
      final tail = b() % 24;
      encoded = Uint8List.fromList(
        [0x30, tail, for (var i = 0; i < tail; i++) b()],
      );
    } else if (shape == 3) {
      final seed = _seedSpki();
      encoded = Uint8List.sublistView(seed, 0, b() % (seed.length + 1));
    } else {
      final seed = _seedSpki();
      final mutations = 1 + (b() % 4);
      for (var m = 0; m < mutations; m++) {
        seed[b() % seed.length] = b();
      }
      encoded = seed;
    }
    cov.recordEdge(32 + (encoded.length % 32));
    final modCeiling = [0, 1, 2, 3, 512][b() % 5];
    final emCeiling = [0, 129, 130, 131, 512][b() % 5];
    final sigLength = b() % 5;
    final signature = Uint8List.fromList(
      [for (var i = 0; i < sigLength; i++) b()],
    );
    final digestLength = [63, 64, 65][b() % 3];
    final digest = Uint8List.fromList(
      [for (var i = 0; i < digestLength; i++) b()],
    );
    final scratch = Uint8List(b() % 8);
    cov.recordEdge(64 + sigLength + digestLength);

    String run() {
      try {
        final outer = Asn1Decoder();
        final key = validateRsaPublicKey(
          decodeX509SubjectPublicKeyInfo(
            outer,
            outer.decodeExact(encoded),
          ),
          RsaPublicKeyPolicy(9, 9, [BigInt.from(3)]),
          Asn1Limits(),
        );
        final verified = verifyRsaPssSha512Signature(
          key,
          signature,
          digest,
          scratch,
          RsaPssSha512SignatureLimits(modCeiling, emCeiling),
        );
        return 'ok:$verified';
      } on RsaPssSha512SignatureLimitsError catch (e) {
        return 'lim:$e';
      } on RsaPssSha512SignatureError catch (e) {
        return 'err:$e';
      } on RsaPublicKeyError catch (e) {
        return 'key:$e';
      } on X509SubjectPublicKeyInfoError catch (e) {
        return 'spki:$e';
      } on Asn1Exception catch (e) {
        return 'asn1:$e';
      } on ArgumentError catch (e) {
        return 'arg:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-verify', ['determinism']);
    }
    if (a.startsWith('ok:')) {
      // Every encoding here is at most 29 bytes, so any key
      // that still validates yields emLen <= 29, below the
      // 130-octet PSS minimum. Acceptance is impossible; any
      // `ok` here is a soundness hole, not luck.
      return OutcomeCrash('impossible-accept', ['model']);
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
/// 1496); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1496)),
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
