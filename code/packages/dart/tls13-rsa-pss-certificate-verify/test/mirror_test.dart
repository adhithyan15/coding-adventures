/// Behavioral mirrors of the Rust
/// `tls13_rsa_pss_certificate_verify` test suite: each `test`
/// below matches one `#[test]` in
/// `tests/tls13_rsa_pss_certificate_verify.rs`, plus a
/// source-hygiene guard proving the port exposes no private
/// RSA operation.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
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

// Generated with OpenSSL 3.6.3 from one 2048-bit RSA key over
// the exact server CertificateVerify input carrying a 0x42
// transcript hash, using fixed PSS salt lengths 32, 48, and 64.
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

const String _sha256InputDigestHex =
    '7299026ceac069ad3d182d6ea2bb4090b7258dcbe9b86ca655f39ef1686e0ee6';

const String _sha384InputDigestHex =
    'e89952f9c31b5d94c0bf0aa2dffd98c94a41087517fc92ccd4c829beaf3808a2'
    '1ebe64d1a33011944bd6ed78eadf13a2';

const String _sha512InputDigestHex =
    'b476ef5d3aff95044655fccf81858278e18d79cd8b291e6ae37ac044a15adca'
    'ded3a83d132afbdc0156f7cb5f316203d3d61694704847e7923d96d15bd04a3e9';

Uint8List _decodeHex(String hexadecimal) => Uint8List.fromList([
      for (var i = 0; i < hexadecimal.length; i += 2)
        int.parse(hexadecimal.substring(i, i + 2), radix: 16),
    ]);

ValidatedRsaPublicKey _validatedKey(List<int> encoded) {
  final outer = Asn1Decoder();
  final root = outer.decodeExact(Uint8List.fromList(encoded));
  final spki = decodeX509SubjectPublicKeyInfo(outer, root);
  final policy = RsaPublicKeyPolicy(
    2048,
    2048,
    [BigInt.from(65537)],
  );
  return validateRsaPublicKey(spki, policy, Asn1Limits());
}

AuthorizedSignatureScheme _authorized(SignatureScheme scheme) =>
    SignatureSchemePolicy([scheme]).select(scheme.wireId);

CertificateVerifyInput _serverInput(
  Uint8List transcriptHash,
  Uint8List storage,
) =>
    buildCertificateVerifyInput(
      CertificateVerifyRole.server,
      TranscriptHashAlgorithm.sha256,
      transcriptHash,
      storage,
    );

void main() {
  group('mirrors', () {
    test('hashes exact input under all authorized profiles', () {
      final inputStorage = Uint8List.fromList(
        List<int>.filled(maximumInputLength, 0xa5),
      );
      final input = _serverInput(
        Uint8List.fromList(List<int>.filled(32, 0x42)),
        inputStorage,
      );

      final cases = [
        (SignatureScheme.rsaPssRsaeSha256, _sha256InputDigestHex),
        (SignatureScheme.rsaPssRsaeSha384, _sha384InputDigestHex),
        (SignatureScheme.rsaPssRsaeSha512, _sha512InputDigestHex),
      ];

      for (final (scheme, expectedHex) in cases) {
        final authorized = _authorized(scheme);
        final hashed = hashTls13CertificateVerifyInput(authorized, input);
        expect(hashed.authorizedScheme, authorized);
        expect(hashed.input, input);
        expect(hashed.digest().asBytes, _decodeHex(expectedHex));
        expect('$hashed', 'HashedTls13CertificateVerifyInput');
      }
    });

    test('verifies all three independent signatures and binds evidence', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);
      final inputStorage = Uint8List.fromList(
        List<int>.filled(maximumInputLength, 0xa5),
      );
      final input = _serverInput(
        Uint8List.fromList(List<int>.filled(32, 0x42)),
        inputStorage,
      );

      final signature256 = _decodeHex(_sha256SignatureHex);
      final message256 = CertificateVerifyMessage(0x0804, signature256);
      final hashed256 = hashTls13CertificateVerifyInput(
        _authorized(SignatureScheme.rsaPssRsaeSha256),
        input,
      );
      final scratch256 = Uint8List.fromList(List<int>.filled(223, 0xa5));
      final verified256 = verifyTls13RsaPssCertificateVerify(
        hashed256,
        message256,
        key,
        scratch256,
        route.Tls13Sha256SignatureLimits(
          sig256.RsaPssSha256SignatureLimits(300, 300),
        ),
      );
      expect(identical(verified256.hashedInput, hashed256), isTrue);
      expect(verified256.signature.message, message256);
      expect(verified256.signature.publicKey.modulus, key.modulus);
      expect('$verified256', 'VerifiedTls13RsaPssCertificateVerify');

      final signature384 = _decodeHex(_sha384SignatureHex);
      final message384 = CertificateVerifyMessage(0x0805, signature384);
      final hashed384 = hashTls13CertificateVerifyInput(
        _authorized(SignatureScheme.rsaPssRsaeSha384),
        input,
      );
      final scratch384 = Uint8List.fromList(List<int>.filled(207, 0xa5));
      verifyTls13RsaPssCertificateVerify(
        hashed384,
        message384,
        key,
        scratch384,
        route.Tls13Sha384SignatureLimits(
          sig384.RsaPssSha384SignatureLimits(256, 256),
        ),
      );

      final signature512 = _decodeHex(_sha512SignatureHex);
      final message512 = CertificateVerifyMessage(0x0806, signature512);
      final hashed512 = hashTls13CertificateVerifyInput(
        _authorized(SignatureScheme.rsaPssRsaeSha512),
        input,
      );
      final scratch512 = Uint8List.fromList(List<int>.filled(191, 0xa5));
      verifyTls13RsaPssCertificateVerify(
        hashed512,
        message512,
        key,
        scratch512,
        route.Tls13Sha512SignatureLimits(
          sig512.RsaPssSha512SignatureLimits(256, 256),
        ),
      );
    });

    test('rejects message and limit substitution before scratch mutation', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);
      final signature = _decodeHex(_sha256SignatureHex);
      final matchingMessage = CertificateVerifyMessage(0x0804, signature);
      final wrongMessage = CertificateVerifyMessage(0x0805, signature);
      final inputStorage = Uint8List.fromList(
        List<int>.filled(maximumInputLength, 0xa5),
      );
      final input = _serverInput(
        Uint8List.fromList(List<int>.filled(32, 0x42)),
        inputStorage,
      );
      final hashed = hashTls13CertificateVerifyInput(
        _authorized(SignatureScheme.rsaPssRsaeSha256),
        input,
      );
      final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));

      try {
        verifyTls13RsaPssCertificateVerify(
          hashed,
          wrongMessage,
          key,
          scratch,
          route.Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(256, 256),
          ),
        );
        fail('expected an error');
      } on Tls13RsaPssCertificateVerifyError catch (error) {
        expect(
          error.kind,
          const SignatureRoutingFailure(
            route.SignatureSchemeMismatch(),
          ),
        );
      }
      expect(scratch, List<int>.filled(223, 0xa5));

      try {
        verifyTls13RsaPssCertificateVerify(
          hashed,
          matchingMessage,
          key,
          scratch,
          route.Tls13Sha384SignatureLimits(
            sig384.RsaPssSha384SignatureLimits(256, 256),
          ),
        );
        fail('expected an error');
      } on Tls13RsaPssCertificateVerifyError catch (error) {
        expect(
          error.kind,
          const SignatureRoutingFailure(
            route.LimitsProfileMismatch(),
          ),
        );
      }
      expect(scratch, List<int>.filled(223, 0xa5));
    });

    test('changed input invalidates signature and diagnostics are redacted',
        () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);
      final signature = _decodeHex(_sha256SignatureHex);
      final message = CertificateVerifyMessage(0x0804, signature);
      final inputStorage = Uint8List.fromList(
        List<int>.filled(maximumInputLength, 0xa5),
      );
      final input = _serverInput(
        Uint8List.fromList(List<int>.filled(32, 0x43)),
        inputStorage,
      );
      final hashed = hashTls13CertificateVerifyInput(
        _authorized(SignatureScheme.rsaPssRsaeSha256),
        input,
      );
      final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));

      try {
        verifyTls13RsaPssCertificateVerify(
          hashed,
          message,
          key,
          scratch,
          route.Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(256, 256),
          ),
        );
        fail('expected an error');
      } on Tls13RsaPssCertificateVerifyError catch (error) {
        expect(
          error.kind,
          isA<SignatureRoutingFailure>().having(
            (kind) => kind.kind,
            'routing kind',
            isA<route.Sha256VerificationFailure>(),
          ),
        );
        // Dart carries the `Display` text (single rendering
        // channel); the struct-`Debug` forms are pinned by the
        // differential's driver-side reconstruction instead.
        final diagnostic = '$hashed $error';
        expect(diagnostic.contains('TLS 1.3, server'), isFalse);
        expect(diagnostic.contains('40992e'), isFalse);
        expect(diagnostic.contains('729902'), isFalse);
        expect(diagnostic.contains('300'), isFalse);
        expect(diagnostic.contains('223'), isFalse);
      }
    });

    test('source exposes no private RSA operation', () {
      final source = File(
        'lib/src/tls13_rsa_pss_certificate_verify.dart',
      ).readAsStringSync();
      expect(source.contains('verifyTls13RsaPssSignature'), isTrue);
      expect(source.contains('sha256.sha256'), isTrue);
      expect(source.contains('sha384.sha384'), isTrue);
      expect(source.contains('sha512.sha512'), isTrue);
      for (final forbidden in [
        'privateExponent',
        'decrypt(',
        'RSAPrivate',
        ' sign(',
      ]) {
        expect(
          source.contains(forbidden),
          isFalse,
          reason: 'forbidden: $forbidden',
        );
      }
    });
  });
}
