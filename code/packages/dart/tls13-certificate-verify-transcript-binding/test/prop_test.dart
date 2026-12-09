/// Property tests for
/// `coding_adventures_tls13_certificate_verify_transcript_binding`,
/// using the in-lane `pbt` package: the bind/advance/continue
/// outcome models over suites, roles, and peer shapes. Fixed
/// seeds.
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
import 'package:coding_adventures_tls13_certificate_verify_transcript_binding/tls13_certificate_verify_transcript_binding.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_rsa_pss_signature_routing/tls13_rsa_pss_signature_routing.dart'
    as route;
import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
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
    'a9a0b8549be6b8be9edb4261bb68f5cdbbc6f668164288368e65f9a615627de3'
    '534435e2e56f80839333265798aac333815d2f5447af611ee6de16a3e86313ea'
    '2be8a53df0c84a3140350095f052d525b386458a9d15d3edb745a5feca28a1d0'
    'e68b13f48274358e97d94136c2cf39c333f970d309323621a880c96a1b7407f2'
    'a0a8af6cec62e8348b861625e60e0945cd4055c3f9b486f67640a4797c5034d'
    'a14e6c6076ff2e5f19345f94540a8054add245613ab4bbab98ef83e4c3944082'
    'e29c492e3a7535cbb10d45686a2f02c1c1fc08f3c6d93cb9c9efabdc3e0494e'
    '609c807eaaaf5d46e9b2b0b1651c7c8c4a09cec15b5b89a3f76d88010ba8303'
    'ed90203010001';

const String _sha256SignatureHex =
    '1daecc6104adf9fdbbc8030b07962ed996bd838fbf21bcc8c54b61922349f02a'
    '22b8ee7ff4830685d98ad22001b6660db8a2228f516dae3478a3c7887ffe8baa'
    'bebf03c0f1baf77af8f1945d2c3634ea0ff5831efc0256cbdb20f1054c691b5d'
    'ff3ab84039265fc095e13d7a7caf6e9ddb38beac7c2c0cc406924f347e39dd90'
    '2d001ad51367942c79edfa88abe8023fde7727fc87579b7899d61f64e67d5685'
    '73437167593f3ff31f0427125e71d3fda83d8d9e72d664d1a80ba7612c8a389'
    '6803024e1763b294df3bc67630d86bd5e89058a019aaac99702ae73b1dc37346'
    '766d4bad7737e4cb49c7a281a03346c18fe6e4e45e937ea72596105aae5972c15';

const String _sha384SignatureHex =
    '397925f7b8c867bf9c28e111235cd45b21dd35d577ba0ea8982fd21eac63184e'
    'caed0dbec5c6f29df08f5514046e320aab951b261b87376bd6a07710403309da'
    'f474dc708bbaca469ff0dc55befe9fa27f95e4e1348b3bbba910e06263c720b6'
    '8aba6f052e52e5d867962ff183252c6f0a2af6a38e236cb6328de648f8288834'
    'ff61c18abeaecbbe99519c592e2b981477e64390c9834b5e4391a7a2f7c4d66'
    'b56af6f915eb38f873db94a670a5e9187b3f73a227deee282893261c58bfed3d'
    'c37de6193492b421be36faabd7b9997e6ee60ec22b76b8c3ab80274b5afb340f'
    '0569dd2acdc593501c13165a806e8f3793d70ef591a660936895014328df4b909';

const String _sha512SignatureHex =
    '9d82fd696b1f292e5312b9af5548f26988770f5fb3b72e860680375fc501a838'
    '7808a799d72e808d4d4b15d17f6b6a7b5524cd72511648e12844a3a56953a49'
    'faeec0885fa7d8908b601a7a00568f684a81c8451929855ccdd60895cc20eb0b'
    'ab1c33d4bd0441717ef53d0ebb5e8a01b4ae91d57505fdf0fba1c69aa6c9b29'
    'e16c977445cf1a8da4bd9b6acb32e5b5317893fae72eab0bbfa62e98d0a31e3'
    'a4a40c3704c8e57f94262e2f14f9b6c7a8e2d173a5258ced0a360a7fdb10adb'
    '7b65433521e8325a74bf35d4acf5a69256195146decc5f69f779236720950b0d'
    'b01b337902bf840cd283b82c3a85dd35e8d24664a7551d0c251c4f4827ca3fda0822';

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

SelectedCipherSuite _selectedSuite(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(4096));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

void main() {
  group('properties', () {
    test('advance model over suites roles and bodies', () {
      // (suite, role, scheme, body shape), then limits profile.
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(0), _b(1)),
        ),
        Gen.tuple3(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(0), _b(3)),
          Gen.integer(_b(0), _b(2)),
        ),
      );
      const suites = [
        CipherSuite.tlsAes128GcmSha256,
        CipherSuite.tlsAes256GcmSha384,
        CipherSuite.tlsChacha20Poly1305Sha256,
      ];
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
      _check(
        'advance',
        checkProperty<((BigInt, BigInt), (BigInt, BigInt, BigInt))>(
          _b(15801),
          PbtOptions(numTests: 300, seed: _b(15801)),
          (rng) => gen.sample(rng),
          (t) {
            final suite = suites[t.$1.$1.toInt()];
            final role = t.$1.$2.toInt() == 0
                ? CertificateVerifyRole.server
                : CertificateVerifyRole.client;
            final scheme = schemes[t.$2.$1.toInt()];
            final bodyShape = t.$2.$2.toInt();
            final limitsProfile = t.$2.$3.toInt();
            // The KAT signatures bind the chacha suite, server
            // role, and exact transcript bytes below.
            final transcriptBytes = Uint8List.fromList(
              'selected transcript prefix through Certificate'.codeUnits,
            );
            final pending = PendingTls13Transcript(TranscriptPolicy(4096));
            pending.update(Uint8List.fromList(transcriptBytes));
            final transcript = pending.select(_selectedSuite(suite));
            final body = switch (bodyShape) {
              0 => _framedBody(scheme, signatures[t.$2.$1.toInt()]),
              1 => Uint8List.fromList([scheme.wireId >> 8]),
              2 => _framedBody(
                  schemes[(t.$2.$1.toInt() + 1) % 3],
                  signatures[t.$2.$1.toInt()],
                ),
              _ => Uint8List.fromList(
                  List<int>.filled(8, 0xaa),
                ),
            };
            route.Tls13RsaPssSignatureLimits limitsFor(int profile) =>
                switch (profile) {
                  0 => route.Tls13Sha256SignatureLimits(
                      sig256.RsaPssSha256SignatureLimits(300, 300),
                    ),
                  1 => route.Tls13Sha384SignatureLimits(
                      sig384.RsaPssSha384SignatureLimits(300, 300),
                    ),
                  _ => route.Tls13Sha512SignatureLimits(
                      sig512.RsaPssSha512SignatureLimits(300, 300),
                    ),
                };
            // The KAT signatures bind a sha256 transcript
            // snapshot: both sha256 suites reproduce it.
            final suiteHashIs256 = suite != CipherSuite.tlsAes256GcmSha384;
            final schemeIndex = schemes.indexOf(scheme);
            try {
              final advanced = verifyAndAdvanceOwnedCertificateVerifyTranscript(
                transcript,
                role,
                SignatureSchemePolicy([scheme]).select(scheme.wireId),
                Uint8List.fromList(body),
                key,
                Uint8List(maximumInputLength),
                Uint8List(4 + body.length),
                Uint8List([223, 207, 191][t.$2.$1.toInt()]),
                limitsFor(limitsProfile),
              );
              // Only the exact KAT shape advances: sha256
              // transcript, server role, matching wire and
              // signature, matching limits.
              if (!suiteHashIs256 ||
                  role != CertificateVerifyRole.server ||
                  bodyShape != 0 ||
                  limitsProfile != schemeIndex) {
                return false;
              }
              return advanced.encodedHandshakeLength == 4 + body.length &&
                  advanced.role == role &&
                  advanced.authorizedScheme.scheme == scheme;
            } on CertificateVerifyTranscriptAdvanceError catch (error) {
              final kind = error.kind;
              if (bodyShape == 1 || bodyShape == 3) {
                return kind is MessageFraming;
              }
              if (bodyShape == 2) {
                // Wrong wire for the hashed scheme.
                return kind is AdvanceSignatureVerification;
              }
              // Exact shape: failures route by transcript/role
              // match, then by limits match.
              if (!suiteHashIs256 || role != CertificateVerifyRole.server) {
                return kind is AdvanceSignatureVerification;
              }
              if (limitsProfile != schemeIndex) {
                return kind is AdvanceSignatureVerification;
              }
              return false;
            }
          },
        ),
      );
    });
  });
}

Uint8List _framedBody(SignatureScheme scheme, Uint8List signature) {
  final wireId = scheme.wireId;
  return Uint8List.fromList([
    (wireId >> 8) & 0xff,
    wireId & 0xff,
    (signature.length >> 8) & 0xff,
    signature.length & 0xff,
    ...signature,
  ]);
}
