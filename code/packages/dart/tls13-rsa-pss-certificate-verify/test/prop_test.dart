/// Property tests for
/// `coding_adventures_tls13_rsa_pss_certificate_verify`,
/// using the in-lane `pbt` package: the hash-evidence model
/// and the substitution-routing model over the KAT key.
/// Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rsa_pss_sha256_signature/rsa_pss_sha256_signature.dart'
    as sig256;
import 'package:coding_adventures_rsa_pss_sha384_signature/rsa_pss_sha384_signature.dart'
    as sig384;
import 'package:coding_adventures_rsa_pss_sha512_signature/rsa_pss_sha512_signature.dart'
    as sig512;
import 'package:coding_adventures_tls13_certificate_verify_input/tls13_certificate_verify_input.dart';
import 'package:coding_adventures_tls13_certificate_verify_message/tls13_certificate_verify_message.dart';
import 'package:coding_adventures_tls13_rsa_pss_certificate_verify/tls13_rsa_pss_certificate_verify.dart';
import 'package:coding_adventures_tls13_rsa_pss_signature_routing/tls13_rsa_pss_signature_routing.dart'
    as route;
import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

const String _publicKeySpkiHex =
    '30820122300d06092a864886f70d01010105000382010f003082010a0282010100'
    'bf2a4ea8f623cf56597004c69545dddfbda858ad98d92f16384fa1c31ecbd7aa'
    '6cb660c6b4d7212cbb09397761a4290a88ba8c456be76c475f9f584d06da26e9'
    '7b4345d27407fae415f476eb90c86314979997e138f024754834c1f04bfe07a3'
    'cb02984c52a2f329b58876fa1c145f2caa269d369810417071bc7569d9ef93534'
    '10d0f4fc6624d5b575cf3f29dcb0e60f79c1bd23d596a80cecfd9eafde22d671'
    'e16d7387468763b41c517ff8eda6e73879203519798ce31ee918ceef79aca31d7'
    'aa2fe9d4d7bdce1b26659ce04dc445c6e5c436c55199ca3e5d5e99ad88ac17ac'
    'e661c034370414a97a79d0ef4f01a68a4618914759475f8fbca835aedb9acd'
    '0203010001';

const String _sha256SignatureHex =
    '40992ed3e07a1ffe7b88a14f520e141ec9c77d2948103071c9ee469e0a44dbe1'
    'a26addd0dd17f5891e8fca5077aa4eb77becf8b02bbeb9a913bc8f801b6d982e'
    '577265b076aa2c3f2437afb9d1d86b8f626189b0d55ad1f92a4b8f7cc599487a'
    '0823f166900bd46db253ed2c5212e35914bcab6ac22f70eec17213e33d85a89c'
    'a5e5500e3b7f53d00f302a4de54c5bbeb69dda3bf6db1908785ea5759095ced1'
    '13c6147a181bbe795746f6bf7b972a0cf88d245ffcda495d3537b20c2f589bfd'
    '81619fd404135f0072d253df455738a15f46a12bb3070eb64e2f1c4121c8dffb'
    '6770db602d38a7239c1e8bd100173966089572a4d09afb3a7b0cb5f7d8fcbb17';

const String _sha384SignatureHex =
    'bebc0e109b0ffdc6e84a8f22f6e20cca967417d7f0fad55edeaa476de1f11c35'
    'a16d77bc461919f7fd3ea2655d4b6f14d9af9996fb3303a3b5e63fb9c7ac5d18'
    'dc29ef15cb66b2078be6798777fa77e1927cd489badf5682279842602d5267c4b'
    '8c352aef657eb9cd4c57b649f7250751cab7a1371a8a6a620946097959425a4e'
    'fadd9267ae41cdbf667ff2f518436d974396876ceaee73e1f259e38e15cdde565'
    'c56b2ce78b69cbe9f56f50194df0a05cf821e1f011da4c56e55793851bb75aa'
    'fd63e31903c2a594cdd7b70c214ad0a20cf143f12484d53bc23902d43f5da086'
    'c0336914bb1d13fca8f46e15b00e4dc655de60d436631cdd7dbec3243fbca90';

const String _sha512SignatureHex =
    '883446c7f846ba2181786423cc6bb9d6a89903d97c5bfb3ed1bbf1a3cc18e528'
    '7dd980049e8638ae618f5544ff8da3de7d48a56648232b267319e3ffc188be16'
    'c7d66f20df82bad0e4158a7a3384031975c41b7a710b8636286cbc49b8ca456e'
    'b781f1beaa79fd6b6545101602b025830251a23f7bc2fd6dfdada751e6ef18ba'
    '25a040e8253d30c7a2cc726b3a44d2a1e18e5ec07d61cf3dcde781dd6f08ee8'
    '85026b0adb4c8dd2553cb5ad7751e18c36c16872b39cd095600cf263c5221613'
    'a061f780922390e7229fa3212912a650b4b6c897614f9e06dcc37c249dd9d98d'
    'd227e7fa1546f91cf8cfb67ff806029276d01d9d333d94ba7d855e7dde5d9d354';

Uint8List _decodeHex(String hexadecimal) => Uint8List.fromList([
      for (var i = 0; i < hexadecimal.length; i += 2)
        int.parse(hexadecimal.substring(i, i + 2), radix: 16),
    ]);

ValidatedRsaPublicKey _validatedKey() {
  final outer = Asn1Decoder();
  final root = outer.decodeExact(_decodeHex(_publicKeySpkiHex));
  return validateRsaPublicKey(
    decodeX509SubjectPublicKeyInfo(outer, root),
    RsaPublicKeyPolicy(2048, 2048, [BigInt.from(65537)]),
    Asn1Limits(),
  );
}

AuthorizedSignatureScheme _authorized(SignatureScheme scheme) =>
    SignatureSchemePolicy([scheme]).select(scheme.wireId);

bool _bytesEqual(Uint8List a, Uint8List b) {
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

void main() {
  group('properties', () {
    test('hash evidence model over roles and inputs', () {
      // (scheme, role, transcript algorithm, transcript fill).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(0), _b(1)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(1)),
          Gen.integer(_b(0), _b(255)),
        ),
      );
      const schemes = [
        SignatureScheme.rsaPssRsaeSha256,
        SignatureScheme.rsaPssRsaeSha384,
        SignatureScheme.rsaPssRsaeSha512,
      ];
      const digestLengths = [32, 48, 64];
      _check(
        'hash evidence',
        checkProperty<((BigInt, BigInt), (BigInt, BigInt))>(
          _b(15201),
          PbtOptions(numTests: 300, seed: _b(15201)),
          (rng) => gen.sample(rng),
          (t) {
            final scheme = schemes[t.$1.$1.toInt()];
            final role = t.$1.$2.toInt() == 0
                ? CertificateVerifyRole.server
                : CertificateVerifyRole.client;
            final transcriptAlgorithm = t.$2.$1.toInt() == 0
                ? TranscriptHashAlgorithm.sha256
                : TranscriptHashAlgorithm.sha384;
            final fill = t.$2.$2.toInt();
            final transcriptHash = Uint8List.fromList(
              List<int>.generate(
                transcriptAlgorithm.outputLength,
                (i) => (fill + i) & 0xff,
              ),
            );
            final storage = Uint8List(maximumInputLength);
            final input = buildCertificateVerifyInput(
              role,
              transcriptAlgorithm,
              transcriptHash,
              storage,
            );
            final authorized = _authorized(scheme);
            final first = hashTls13CertificateVerifyInput(authorized, input);
            final second = hashTls13CertificateVerifyInput(authorized, input);
            // Deterministic, profile-bound, and borrowing the input.
            return first.digest().asBytes.length ==
                    digestLengths[schemes.indexOf(scheme)] &&
                _bytesEqual(
                  first.digest().asBytes,
                  second.digest().asBytes,
                ) &&
                first.authorizedScheme == authorized &&
                identical(first.input, input);
          },
        ),
      );
    });

    test('substitution model over wires and limits', () {
      // (scheme, wire profile, limits profile), each 0..2.
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(2)),
        Gen.integer(_b(0), _b(2)),
        Gen.integer(_b(0), _b(2)),
      );
      const schemes = [
        SignatureScheme.rsaPssRsaeSha256,
        SignatureScheme.rsaPssRsaeSha384,
        SignatureScheme.rsaPssRsaeSha512,
      ];
      final key = _validatedKey();
      final signatures = [
        _decodeHex(_sha256SignatureHex),
        _decodeHex(_sha384SignatureHex),
        _decodeHex(_sha512SignatureHex),
      ];
      final storage = Uint8List(maximumInputLength);
      final input = buildCertificateVerifyInput(
        CertificateVerifyRole.server,
        TranscriptHashAlgorithm.sha256,
        Uint8List.fromList(List<int>.filled(32, 0x42)),
        storage,
      );
      route.Tls13RsaPssSignatureLimits limitsFor(int profile) =>
          switch (profile) {
            0 => route.Tls13Sha256SignatureLimits(
                sig256.RsaPssSha256SignatureLimits(300, 300),
              ),
            1 => route.Tls13Sha384SignatureLimits(
                sig384.RsaPssSha384SignatureLimits(256, 256),
              ),
            _ => route.Tls13Sha512SignatureLimits(
                sig512.RsaPssSha512SignatureLimits(256, 256),
              ),
          };
      Uint8List scratchFor(int scheme) =>
          Uint8List.fromList(List<int>.filled([223, 207, 191][scheme], 0xa5));
      _check(
        'substitution',
        checkProperty<(BigInt, BigInt, BigInt)>(
          _b(15202),
          PbtOptions(numTests: 300, seed: _b(15202)),
          (rng) => gen.sample(rng),
          (t) {
            final schemeIndex = t.$1.toInt();
            final wireIndex = t.$2.toInt();
            final limitsIndex = t.$3.toInt();
            final hashed = hashTls13CertificateVerifyInput(
              _authorized(schemes[schemeIndex]),
              input,
            );
            // The signature travels with the wire profile.
            final message = CertificateVerifyMessage(
              schemes[wireIndex].wireId,
              signatures[wireIndex],
            );
            try {
              final verified = verifyTls13RsaPssCertificateVerify(
                hashed,
                message,
                key,
                scratchFor(schemeIndex),
                limitsFor(limitsIndex),
              );
              if (wireIndex != schemeIndex || limitsIndex != schemeIndex) {
                return false;
              }
              // The KAT signatures were made over this exact
              // hashed input, so the matched route verifies
              // and binds the retained evidence.
              return identical(verified.hashedInput, hashed) &&
                  verified.signature.profile ==
                      [
                        route.RsaPssSignatureProfile.sha256,
                        route.RsaPssSignatureProfile.sha384,
                        route.RsaPssSignatureProfile.sha512,
                      ][schemeIndex];
            } on Tls13RsaPssCertificateVerifyError catch (e) {
              final kind = e.kind;
              if (kind is! SignatureRoutingFailure) {
                return false;
              }
              if (wireIndex != schemeIndex) {
                return kind.kind is route.SignatureSchemeMismatch;
              }
              if (limitsIndex != schemeIndex) {
                return kind.kind is route.LimitsProfileMismatch;
              }
              return false;
            }
          },
        ),
      );
    });
  });
}
