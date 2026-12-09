/// Behavioral mirrors of the Rust
/// `rsa_pss_sha256_signature` test suite: each `test` below
/// matches one `#[test]` in
/// `tests/rsa_pss_sha256_signature.rs`, plus a source-hygiene
/// guard proving the port exposes no private RSA operation.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_sha256/rsa_pss_sha256.dart' as pss;
import 'package:coding_adventures_rsa_pss_sha256_signature/rsa_pss_sha256_signature.dart';
import 'package:coding_adventures_rsa_public_operation/rsa_public_operation.dart'
    as op;
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

const List<int> _rsaOidDer = [
  0x2a,
  0x86,
  0x48,
  0x86,
  0xf7,
  0x0d,
  0x01,
  0x01,
  0x01
];

const List<int> _messageDigest = [
  0xba,
  0x78,
  0x16,
  0xbf,
  0x8f,
  0x01,
  0xcf,
  0xea,
  0x41,
  0x41,
  0x40,
  0xde,
  0x5d,
  0xae,
  0x22,
  0x23,
  0xb0,
  0x03,
  0x61,
  0xa3,
  0x96,
  0x17,
  0x7a,
  0x9c,
  0xb4,
  0x10,
  0xff,
  0x61,
  0xf2,
  0x00,
  0x15,
  0xad,
];

// Generated and independently verified with OpenSSL 3.6.3:
//   printf abc | openssl dgst -sha256 -sign key.pem
//     -sigopt rsa_padding_mode:pss -sigopt rsa_pss_saltlen:32
//     -sigopt rsa_mgf1_md:sha256
const String _publicKeySpkiHex =
    '30820122300d06092a864886f70d01010105000382010f003082010a0282010100'
    'ac96fb34646a306afec2a8545dcaaef78c069ca9bdc2f6fb66af02040351b113'
    '5ebd7c4b18b532e6a338c4fea764701d2acd04258c0dc898878ea009e9ae61d9'
    'dda6e2a28a905225c063a1f96abcab6e8b1148f4c135cd8b38e494afa17f264f'
    'c8ae075b22287ff98eed6eb293f1819a36f4aa0e5020ddb696dbd76f592af5b0'
    'f23d6f41b16998ba03d96f597d0da8370f12c4c443879c70eccf7b45893345f2'
    '9337a011b55d064eea3e0ad22762d83717502e65ef2163fa0437c7affe0be0b10'
    'e14f9fd92167c2122e9f644d39b4c0947985f51e457b19c1bceb366e0e2e289e'
    'a289b0ba47355ea9e85dd7288d2ac10e71639bfaad5688b8c1dfee024e8df870'
    '203010001';

const String _signatureHex =
    '1812c438852ffeda56668b298f2258356d22391f2ad7db12770d08f47e57d73c'
    '9257615fa19f5d68243510ded463a48ddd9852a1de96182d24d8fa922bcc15e9'
    'e57c2a024c798395da5bf4c3bb60286bbe01642cbff13ef8c9fa15f56c633430'
    '5d47f20f31fd9af14b3bf08237d4061e7a836748756e0b76acaa30c40e4d8e0'
    '0e3956198a25d285e2e1953677cc5b04ee3ee53025b4441b41067c7d07974014'
    '7993394b185ebe60922469d7a183348aeb284d278482eb9cd8b4189fd2a15e5f'
    '1054dc4e32aa8493b787b0a243e7b19d2fe53ffa89609019fbc4a64285d65448'
    '856a49b501c105db93df05e661b43c6c71e3a5412cc7647c86eb20856f4e840f3';

// Deterministically generated from two probable primes, then
// independently checked with Python's exact modular
// exponentiation. The 2,049-bit modulus makes RSAVP1 return
// 257 octets while RFC 8017 PSS uses a 256-octet EM.
const String _oddWidthModulusHex =
    '0169d393260bb466b9c9e41238e2d18d81edbb6ae3752fccd1fbf7a08c9f41a6'
    '909c231d2d5af9270de609153f793d97127d2e139441495ccef282776a32104a8'
    '80d3674b731f6481961dffdaa1d4982fb7b7c9a520cea7dabf5ec50a6baff895'
    '80d5f2b66c70a7d5facd36870dcc6377a9e50a8aed0dddbe646b06cc037ac31d'
    '38ce0bc3a34073cbe1de333047b6194e3742f5fa3e9b40deb20ab72ee04572b8'
    '1b40bbbc63559211e20fd7422b4a6cd2db6aec66123905d530ce21ecf10db7ae'
    'a3d81aefe45a96ff87e7deef38a4ef7331205b9fe9725c86bf5743ab28ed067c'
    'ea44ae606eeb0f4e9419e386df07de4d4fb822d7d43f8730deafefcf41b8801a9';

const String _oddWidthSignatureHex =
    '005f87e840997c6ad47b82151e79246cf8e21539237eb48788df4ae035214aa07'
    'fc38647d307793f59458c37b054c7910588d2beb08083000bad7ac821ca0babea'
    '91055200fc44456ce04cf479ec9f508713293ffd1c5b0feae5110af0e77cc557c'
    '6a86eb4fe8798d3686b0c4bc875d3dd33d19a78f7fcd7e13eed2120d4a071cd'
    '77bb72d30d77e72099e1b526a343df64269b165a95f53d36834fecd9bbee4e1a'
    'dcc1241d9ee8e2fb823d9f9fe672142a885fe235fa119b80280cebfe6fd41990d'
    '10e71562f1040a3f18d266d44f89df8e45d0830a4743615361d4ff0bc3ab66cd'
    '8654481f3120a635c40d599f46c00e7fca2db3d7b9e7b55de7ccde65f52f417';

Uint8List _decodeHex(String hexadecimal) => Uint8List.fromList([
      for (var i = 0; i < hexadecimal.length; i += 2)
        int.parse(hexadecimal.substring(i, i + 2), radix: 16),
    ]);

Uint8List _length(int length) {
  if (length < 128) {
    return Uint8List.fromList([length]);
  }
  final bytes = ByteData(8)..setUint64(0, length);
  final raw = bytes.buffer.asUint8List();
  final first = raw.indexWhere((byte) => byte != 0);
  final encoded = raw.sublist(first);
  return Uint8List.fromList([0x80 | encoded.length, ...encoded]);
}

Uint8List _tlv(int tag, List<int> value) =>
    Uint8List.fromList([tag, ..._length(value.length), ...value]);

Uint8List _sequence(List<Uint8List> fields) {
  final value = [for (final field in fields) ...field];
  return _tlv(0x30, value);
}

Uint8List _positiveInteger(List<int> magnitude) {
  final contents = <int>[];
  if (magnitude.isNotEmpty && magnitude.first & 0x80 != 0) {
    contents.add(0);
  }
  contents.addAll(magnitude);
  return _tlv(0x02, contents);
}

Uint8List _spki(List<int> modulus) {
  final exponentBytes = ByteData(8)..setUint64(0, 65537);
  final exponent = _positiveInteger(
    exponentBytes.buffer.asUint8List().sublist(5),
  );
  final key = _sequence([_positiveInteger(modulus), exponent]);
  final algorithm = _sequence([
    _tlv(0x06, _rsaOidDer),
    Uint8List.fromList([0x05, 0x00]),
  ]);
  return _sequence([
    algorithm,
    _tlv(0x03, [0, ...key])
  ]);
}

ValidatedRsaPublicKey _validatedKey(List<int> encoded, int modulusBits) {
  final outer = Asn1Decoder();
  final root = outer.decodeExact(Uint8List.fromList(encoded));
  final spki = decodeX509SubjectPublicKeyInfo(outer, root);
  final policy = RsaPublicKeyPolicy(
    modulusBits,
    modulusBits,
    [BigInt.from(65537)],
  );
  return validateRsaPublicKey(spki, policy, Asn1Limits());
}

RsaPssSha256SignatureLimits _limits() => RsaPssSha256SignatureLimits(256, 256);

void main() {
  group('mirrors', () {
    test('verifies independent signature and binds exact inputs', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final signature = _decodeHex(_signatureHex);
      final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));

      final verified = verifyRsaPssSha256Signature(
        key,
        signature,
        Uint8List.fromList(_messageDigest),
        scratch,
        _limits(),
      );

      expect(verified.publicKey.modulus, key.modulus);
      expect(verified.signature, signature);
      expect(verified.messageDigest, _messageDigest);
      expect('$verified', 'VerifiedRsaPssSha256Signature');
      expect(scratch.sublist(0, 190), List<int>.filled(190, 0));
      expect(scratch[190], 0x01);
    });

    test('verifies modulus width one byte larger than encoded message', () {
      final modulus = _decodeHex(_oddWidthModulusHex);
      final encodedKey = _spki(modulus);
      final key = _validatedKey(encodedKey, 2049);
      final signature = _decodeHex(_oddWidthSignatureHex);
      final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));

      final verified = verifyRsaPssSha256Signature(
        key,
        signature,
        Uint8List.fromList(_messageDigest),
        scratch,
        RsaPssSha256SignatureLimits(257, 256),
      );

      expect(verified.publicKey.modulusBits, 2049);
      expect(verified.signature, signature);
      expect(scratch.sublist(0, 190), List<int>.filled(190, 0));
      expect(scratch[190], 0x01);
    });

    test('rejects nonzero modulus width prefix before scratch mutation', () {
      final modulus = _decodeHex(_oddWidthModulusHex);
      final encodedKey = _spki(modulus);
      final key = _validatedKey(encodedKey, 2049);
      final signature = Uint8List.fromList(modulus);
      for (var i = signature.length - 1; i >= 0; i--) {
        if (signature[i] != 0) {
          signature[i] -= 1;
          break;
        }
        signature[i] = 0xff;
      }
      final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));

      try {
        verifyRsaPssSha256Signature(
          key,
          signature,
          Uint8List.fromList(_messageDigest),
          scratch,
          RsaPssSha256SignatureLimits(257, 256),
        );
        fail('expected an error');
      } on RsaPssSha256SignatureError catch (error) {
        expect(
          error.kind,
          const Sha256SignatureNonzeroEncodedMessagePrefix(),
        );
      }
      expect(scratch, List<int>.filled(223, 0xa5));
    });

    test('rejects public operation failures before scratch mutation', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final signature = _decodeHex(_signatureHex);

      final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));
      try {
        verifyRsaPssSha256Signature(
          key,
          Uint8List.sublistView(signature, 0, 255),
          Uint8List.fromList(_messageDigest),
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha256SignatureError catch (error) {
        expect(
          error.kind,
          const Sha256SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.signatureLengthMismatch,
          ),
        );
      }
      expect(scratch, List<int>.filled(223, 0xa5));

      final smallLimits = RsaPssSha256SignatureLimits(255, 256);
      try {
        verifyRsaPssSha256Signature(
          key,
          signature,
          Uint8List.fromList(_messageDigest),
          scratch,
          smallLimits,
        );
        fail('expected an error');
      } on RsaPssSha256SignatureError catch (error) {
        expect(
          error.kind,
          const Sha256SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.modulusTooLong,
          ),
        );
      }
      expect(scratch, List<int>.filled(223, 0xa5));
    });

    test('rejects encoded message and digest failures', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final signature = _decodeHex(_signatureHex);
      final scratch = Uint8List(223);

      final tamperedSignature = Uint8List.fromList(signature);
      tamperedSignature[255] ^= 0x01;
      try {
        verifyRsaPssSha256Signature(
          key,
          tamperedSignature,
          Uint8List.fromList(_messageDigest),
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha256SignatureError catch (error) {
        expect(error.kind, isA<Sha256SignatureEncodedMessage>());
      }

      final wrongDigest = Uint8List.fromList(_messageDigest);
      wrongDigest[31] ^= 0x01;
      try {
        verifyRsaPssSha256Signature(
          key,
          signature,
          wrongDigest,
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha256SignatureError catch (error) {
        expect(
          error.kind,
          const Sha256SignatureEncodedMessage(
            pss.Sha256HashMismatch(),
          ),
        );
      }
    });

    test('rejects wrong scratch length before scratch mutation', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final signature = _decodeHex(_signatureHex);
      final scratch = Uint8List.fromList(List<int>.filled(222, 0xa5));

      try {
        verifyRsaPssSha256Signature(
          key,
          signature,
          Uint8List.fromList(_messageDigest),
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha256SignatureError catch (error) {
        expect(
          error.kind,
          const Sha256SignatureEncodedMessage(
            pss.DataBlockScratchLengthMismatch(),
          ),
        );
      }
      expect(scratch, List<int>.filled(222, 0xa5));
    });

    test('validates limits and redacts failures', () {
      RsaPssSha256SignatureLimitsError zeroModulus;
      try {
        RsaPssSha256SignatureLimits(0, 256);
        fail('expected an error');
      } on RsaPssSha256SignatureLimitsError catch (error) {
        zeroModulus = error;
      }
      expect(
        zeroModulus.kind,
        const Sha256SignatureLimitsPublicOperation(
          op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
        ),
      );
      RsaPssSha256SignatureLimitsError smallMessage;
      try {
        RsaPssSha256SignatureLimits(256, 65);
        fail('expected an error');
      } on RsaPssSha256SignatureLimitsError catch (error) {
        smallMessage = error;
      }
      expect(
        smallMessage.kind,
        const Sha256SignatureLimitsEncodedMessage(
          pss.Sha256LimitsLayout(layout.MaximumEncodedMessageTooSmall()),
        ),
      );

      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));
      RsaPssSha256SignatureError error;
      try {
        verifyRsaPssSha256Signature(
          key,
          Uint8List.fromList(List<int>.filled(255, 0x7d)),
          Uint8List.fromList(_messageDigest),
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha256SignatureError catch (e) {
        error = e;
      }
      // Dart carries the reference `Display` text (single
      // rendering channel); the `{:?}` kind spellings ride
      // inside it, and the differential pins the struct-`Debug`
      // forms independently.
      expect(
        '$zeroModulus',
        'RSA-PSS SHA-256 signature limits error '
            'PublicOperation(ZeroMaximumModulusBytes)',
      );
      expect(
        '$smallMessage',
        'RSA-PSS SHA-256 signature limits error '
            'EncodedMessage(Layout(MaximumEncodedMessageTooSmall))',
      );
      expect(
        '$error',
        'RSA-PSS SHA-256 signature error '
            'PublicOperation(SignatureLengthMismatch)',
      );
      for (final rendered in [
        '$zeroModulus',
        '$smallMessage',
        '$error',
      ]) {
        expect(rendered.contains('223'), isFalse);
        expect(rendered.contains('255'), isFalse);
        expect(rendered.contains('65'), isFalse);
        expect(rendered.contains('0x7d'), isFalse);
      }
    });

    test('source exposes no private RSA operation', () {
      final source = File(
        'lib/src/rsa_pss_sha256_signature.dart',
      ).readAsStringSync();
      expect(source.contains('recoverEncodedMessage'), isTrue);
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
