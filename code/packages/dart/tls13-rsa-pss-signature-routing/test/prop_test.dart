/// Property tests for
/// `coding_adventures_tls13_rsa_pss_signature_routing`,
/// using the in-lane `pbt` package: the full routing-matrix
/// model and the digest-factory model. Fixed seeds.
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
import 'package:coding_adventures_tls13_certificate_verify_message/tls13_certificate_verify_message.dart';
import 'package:coding_adventures_tls13_rsa_pss_signature_routing/tls13_rsa_pss_signature_routing.dart';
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
    'aaf4c35e78d18d27c6c5646b734fb1f2c5e34d59a6c346ed4e307b1f799fa57f'
    '9c2fc8f478dda0568fb7d9a008c69d9a4f3578cff390a2f4d1f91ea1a234e780'
    'faca60d56065bdc7f4e73845184e64a2ce87472c5e861eb8937d5bf1fece87095'
    'a5f69e3150a360e126f824252aba0d2c8d96cc016f03bdea7c68d5ade583b6e1'
    '88147bc96aa39fc76570785dabc9c39e98154e9fe147df2abda7a044217c96cc'
    '8932475c26db06599f4230accb2f991019acaf8181daacc0a096980219d53bd1'
    'f84cf83c0b439dae1c81ccbee5afb7094286ef933f65c717b26e635b6c55a2ad'
    'd045cf3a09045e32f851692d09f0f5e0fcb0ace77630893f469dcfa01bb1865'
    '0203010001';

const String _sha256SignatureHex =
    '07eeaf24fce70839e27694cfbd48eb8f9c0edb4e01758772109e69d468cc65d0'
    'e7b005d8e98506076b94ca7be1aa7da91e3bd205342c3ec68b5a824507d0598c'
    '150784bcdb2e03b189f24fc2d3872c9c945fa6c2b24ddc7e3e669ab62d019932'
    '73133addb1d87e703e7c7b0039c2871e96781a65fcfeb7f10eb0065dcbcb07ef'
    '35d850e00a707f5154ca9c830e3927ea9953192e05728e847a704ceb92b9711ab'
    '431ae023b216f070c8cbe5413a3d841b34df8fb4ca4122517dec393296251889f'
    '587d41d907fa03124c7f18e4f7c9185bada7ec2cb246a3724ca810bdf355279d'
    'ea8400ef781f7d079b80a48ff573b11d24bd965e6cd6ec8b30ea8070633afd';

const String _sha384SignatureHex =
    '54fd69d049c18f455c319f4f7b831468b622ecc026948a189af8cd07db7a161a'
    'edbdfa3239855232fd3264a7899e09d2f11572786ffb04a7ac4588883e063311'
    '0a70ff3cf862a588db37fdcffdcf9c89e59a94879abda2eab91d26223e10ce09'
    '27cc328bfab322d3530ffb5338b5ffb83d29e10ca2ecfdecccdc357842f787307'
    'fbe9dd7b611ef17b4bfbd305c3c837d177ab9e4ef0a71342b3a842385f73bc1'
    '22d0903f6f070c5f078ef61f1cc42a1de110b2e3185978cdae6162bccdd6b01f'
    'e02e7317018500b2acbfea7a6a3bf294a70609e80ea609f35b2ebd9bab5f21bd'
    '1c6bf6a556e1ec6d00c4c5e2f4232599aafad54049e85dca559754464d8a9e5d';

const String _sha512SignatureHex =
    '2e92d44a73a0e37e2f1e834aacb61dbf284c0fefd3987ba44266af1abd1eea5c'
    '43da67199cd029117c4afc97ad9d82b02d6538ba5528004570c08e11d4d30944'
    'f45d1102405eaae08992e9ae79c1a172617ba1ec424f72ce93cfc6d6d39b5b09'
    '2bb4ab6fac5f88e34ca83678cc3c5df54d40ae8c9a0c47983a8b07b8fa99fa0'
    'f1cce4e625e4ec776758d9a0c10a7d3591ca78e4a159e4ce7f20f83bb737630'
    '9a6c1247aeee0f8174133386b17b1659f41f972e4b997043e11ccb4d0382b5ef'
    'e3b0670b80c84becc8c741a0df1b33d3bf9d9ee682d7d61b9c2fa91b94013337'
    '122f5754eba31bdacba2082ea642c6e2da817d8499b15bf6b55d25c62e459afaec';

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

void main() {
  group('properties', () {
    test('routing matrix model over all profile combos', () {
      // (scheme, wire, digest profile, limits profile), each 0..2.
      pick() => Gen.integer(_b(0), _b(2));
      final gen = Gen.tuple2(
        Gen.tuple2(pick(), pick()),
        Gen.tuple2(pick(), pick()),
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
      RsaPssMessageDigest digestFor(int profile) => switch (profile) {
            0 => Sha256MessageDigest(Uint8List(32)),
            1 => Sha384MessageDigest(Uint8List(48)),
            _ => Sha512MessageDigest(Uint8List(64)),
          };
      Tls13RsaPssSignatureLimits limitsFor(int profile) => switch (profile) {
            0 => Tls13Sha256SignatureLimits(
                sig256.RsaPssSha256SignatureLimits(256, 256),
              ),
            1 => Tls13Sha384SignatureLimits(
                sig384.RsaPssSha384SignatureLimits(256, 256),
              ),
            _ => Tls13Sha512SignatureLimits(
                sig512.RsaPssSha512SignatureLimits(256, 256),
              ),
          };
      Uint8List scratchFor(int scheme) => Uint8List([223, 207, 191][scheme]);
      _check(
        'routing matrix',
        checkProperty<((BigInt, BigInt), (BigInt, BigInt))>(
          _b(15001),
          PbtOptions(numTests: 400, seed: _b(15001)),
          (rng) => gen.sample(rng),
          (t) {
            final schemeIndex = t.$1.$1.toInt();
            final wireIndex = t.$1.$2.toInt();
            final digestIndex = t.$2.$1.toInt();
            final limitsIndex = t.$2.$2.toInt();
            final scheme = schemes[schemeIndex];
            // The signature travels with the wire profile, so a
            // routed call always sees a well-formed 256-octet sig.
            final message = CertificateVerifyMessage(
              schemes[wireIndex].wireId,
              signatures[wireIndex],
            );
            try {
              verifyTls13RsaPssSignature(
                _authorized(scheme),
                message,
                key,
                digestFor(digestIndex),
                scratchFor(schemeIndex),
                limitsFor(limitsIndex),
              );
              // Zero digests never match the KAT signatures.
              return false;
            } on Tls13RsaPssSignatureRoutingError catch (e) {
              if (wireIndex != schemeIndex) {
                return e.kind is SignatureSchemeMismatch;
              }
              if (digestIndex != schemeIndex) {
                return e.kind is DigestProfileMismatch;
              }
              if (limitsIndex != schemeIndex) {
                return e.kind is LimitsProfileMismatch;
              }
              // Routed: the fixed verifier rejects the zero
              // digest through its own profile channel.
              return switch (schemeIndex) {
                0 => e.kind is Sha256VerificationFailure,
                1 => e.kind is Sha384VerificationFailure,
                _ => e.kind is Sha512VerificationFailure,
              };
            }
          },
        ),
      );
    });

    test('digest factory model over hostile lengths', () {
      // (profile, length index).
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(2)),
        Gen.integer(_b(0), _b(10)),
      );
      const lengths = [0, 31, 32, 33, 47, 48, 49, 63, 64, 65, 80];
      const wanted = [32, 48, 64];
      _check(
        'digest factory',
        checkProperty<(BigInt, BigInt)>(
          _b(15002),
          PbtOptions(numTests: 200, seed: _b(15002)),
          (rng) => gen.sample(rng),
          (t) {
            final profile = t.$1.toInt();
            final length = lengths[t.$2.toInt()];
            RsaPssMessageDigest build() => switch (profile) {
                  0 => Sha256MessageDigest(Uint8List(length)),
                  1 => Sha384MessageDigest(Uint8List(length)),
                  _ => Sha512MessageDigest(Uint8List(length)),
                };
            try {
              final digest = build();
              return length == wanted[profile] &&
                  digest.asBytes.length == length;
            } on ArgumentError {
              return length != wanted[profile];
            }
          },
        ),
      );
    });
  });
}
