/// Behavioral mirrors of the Rust
/// `rsa_pss_sha384_signature` test suite: each `test` below
/// matches one `#[test]` in
/// `tests/rsa_pss_sha384_signature.rs`, plus a source-hygiene
/// guard proving the port exposes no private RSA operation.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_sha384/rsa_pss_sha384.dart' as pss;
import 'package:coding_adventures_rsa_pss_sha384_signature/rsa_pss_sha384_signature.dart';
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
  0xcb,
  0x00,
  0x75,
  0x3f,
  0x45,
  0xa3,
  0x5e,
  0x8b,
  0xb5,
  0xa0,
  0x3d,
  0x69,
  0x9a,
  0xc6,
  0x50,
  0x07,
  0x27,
  0x2c,
  0x32,
  0xab,
  0x0e,
  0xde,
  0xd1,
  0x63,
  0x1a,
  0x8b,
  0x60,
  0x5a,
  0x43,
  0xff,
  0x5b,
  0xed,
  0x80,
  0x86,
  0x07,
  0x2b,
  0xa1,
  0xe7,
  0xcc,
  0x23,
  0x58,
  0xba,
  0xec,
  0xa1,
  0x34,
  0xc8,
  0x25,
  0xa7,
];

// Generated and independently verified with OpenSSL 3.6.3:
//   printf abc | openssl dgst -sha384 -sign key.pem
//     -sigopt rsa_padding_mode:pss -sigopt rsa_pss_saltlen:48
//     -sigopt rsa_mgf1_md:sha384
const String _publicKeySpkiHex =
    '30820122300d06092a864886f70d01010105000382010f003082010a0282010100'
    '8e19de3e4510adc9a157c077f1be08a32c351b3e65a47a1f4601f325900aec55'
    'd9a7911b3c26d6d9b47ec8e789491d228e71cc7559ecc5b23e9a50345f72f02a'
    '17271c63acd3a577f9120b97cdffc3f0254bfe01024519096f763db3bbb28e79'
    '094bcc46e184b46799ec49d5309081d37603b440fce446348a829ad3ced082bc'
    'cff16e8371e4bbc3858e25ef437356a30ff7fc6c14d9ac512c1483571d30271c'
    '18702de4b6b78d9b6ad2f5a4ba581631997fa83b6ba4053d3fb07ce10897b776'
    '093c282f84da0e08674008c2cc00d1da85d39c3c66e8c1abf447644a456388ae'
    'c718b6889915cc1afd1058b78fd0eeee35fd0fb0196c7473438f6aa6d12547af'
    '0203010001';

const String _signatureHex =
    '2638a63dcf02877f80d58ecd0e7e0bd0668d2afd4c6deb0e4e9d1ed593ee570f'
    '7de7e0a3738ff7fcf429beca5eadbe530efc34bfea5ee83ce62620e80799b7e0'
    'e854f1c08ba65518d76ece5416253cb203909eb758351d3e6ada5c624fbef7a6'
    '5804f0b74808f6aba3831afd8d4668726d141ef96eac1556b5a3b064068882cf'
    '98dc0e57f43be91841281588d52e077012aeaa0bc32dd6542bf24bfdebe6b887'
    '79939d0356f5b24e18d4a5d44427a84c31cc4e78cf717b28ea08141f911db9e9'
    '25d62162c042b5b448f24a06b2f91776e0fb6fed9d0fcaba629c9b35ec8f1cc6'
    '757e71a2582ed90f21e4fa20c23e21f8cdf793b19593a3a0744b70343805802a';

// Deterministically generated from two probable primes, then
// independently checked with Python's exact modular
// exponentiation. The 2,049-bit modulus makes RSAVP1 return
// 257 octets while RFC 8017 PSS uses a 256-octet EM.
const String _oddWidthModulusHex =
    '01639872eec01d14bed52fbc0272b9640a022e29e111b5fc2b3255b0e9b45082'
    '01d5e3a40ebac09de9f2850afcc898b86fb20db478fdd62cb9bb3fe2b1ae6b89'
    '8e5821957e25e8b642db8201358f17eeaf4d81b9fafd5b4c230c66a09d7a6402'
    '44d8515416d510931b95f0e0a9128ecefa902912b94d4cda8cf1e731fd91e90f'
    'c03ef5ea7bfa30aadb2a042cadff6ac2504e766a7adff1f78a3c63a285702782'
    'e69b08bbe1f76d5406d1bda99ef3db8e85be7d7fce7e88593cfa54fac77aeb65'
    'b961ef319f57ce5a7f2123b34fd62f2f5295c855a83dd0a87a76d32851d3ddee'
    '297955b78cc6a02579c6c747705b55ba787db722a25c108cf72d48caf296812fd1';

const String _oddWidthSignatureHex =
    '005ffa4066671c9f358c3da7ef1c3c37e3d8cb63c715037737b9bd6b980a14f3'
    '230601cf8d49b69d5a265665b885cb9aef0864417cfaded54a96d501e5254d7b'
    '3c331567e129790d26422b48c81a049506bb9674a55df3304bf06435e3ba374c'
    'a14600420892977e5965f7ba039c38a903aed555795865c27ad01eaf889d90c5'
    'd21a7e2b254f705711826d4307596e24bd86fff3d92efc2557022d0bf5ef034d'
    '1b43104c9943a9944d54a8537c8c3061050dff7d8ce042509839096d98a0ef1a'
    'c146c73c9f609d38ea4685cf83a8c947116c546c3766266df9f816a3636d7b78'
    '60019a8dc6fef156ed2bd66e39e88f23b89a6b47f58af5c984f3010cee9ce17ddf';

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

RsaPssSha384SignatureLimits _limits() => RsaPssSha384SignatureLimits(256, 256);

void main() {
  group('mirrors', () {
    test('verifies independent signature and binds exact inputs', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final signature = _decodeHex(_signatureHex);
      final scratch = Uint8List.fromList(List<int>.filled(207, 0xa5));

      final verified = verifyRsaPssSha384Signature(
        key,
        signature,
        Uint8List.fromList(_messageDigest),
        scratch,
        _limits(),
      );

      expect(verified.publicKey.modulus, key.modulus);
      expect(verified.signature, signature);
      expect(verified.messageDigest, _messageDigest);
      expect('$verified', 'VerifiedRsaPssSha384Signature');
      expect(scratch.sublist(0, 158), List<int>.filled(158, 0));
      expect(scratch[158], 0x01);
    });

    test('verifies modulus width one byte larger than encoded message', () {
      final modulus = _decodeHex(_oddWidthModulusHex);
      final encodedKey = _spki(modulus);
      final key = _validatedKey(encodedKey, 2049);
      final signature = _decodeHex(_oddWidthSignatureHex);
      final scratch = Uint8List.fromList(List<int>.filled(207, 0xa5));

      final verified = verifyRsaPssSha384Signature(
        key,
        signature,
        Uint8List.fromList(_messageDigest),
        scratch,
        RsaPssSha384SignatureLimits(257, 256),
      );

      expect(verified.publicKey.modulusBits, 2049);
      expect(verified.signature, signature);
      expect(scratch.sublist(0, 158), List<int>.filled(158, 0));
      expect(scratch[158], 0x01);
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
      final scratch = Uint8List.fromList(List<int>.filled(207, 0xa5));

      try {
        verifyRsaPssSha384Signature(
          key,
          signature,
          Uint8List.fromList(_messageDigest),
          scratch,
          RsaPssSha384SignatureLimits(257, 256),
        );
        fail('expected an error');
      } on RsaPssSha384SignatureError catch (error) {
        expect(
          error.kind,
          const Sha384SignatureNonzeroEncodedMessagePrefix(),
        );
      }
      expect(scratch, List<int>.filled(207, 0xa5));
    });

    test('rejects public operation failures before scratch mutation', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final signature = _decodeHex(_signatureHex);

      final scratch = Uint8List.fromList(List<int>.filled(207, 0xa5));
      try {
        verifyRsaPssSha384Signature(
          key,
          Uint8List.sublistView(signature, 0, 255),
          Uint8List.fromList(_messageDigest),
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha384SignatureError catch (error) {
        expect(
          error.kind,
          const Sha384SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.signatureLengthMismatch,
          ),
        );
      }
      expect(scratch, List<int>.filled(207, 0xa5));

      final smallLimits = RsaPssSha384SignatureLimits(255, 256);
      try {
        verifyRsaPssSha384Signature(
          key,
          signature,
          Uint8List.fromList(_messageDigest),
          scratch,
          smallLimits,
        );
        fail('expected an error');
      } on RsaPssSha384SignatureError catch (error) {
        expect(
          error.kind,
          const Sha384SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.modulusTooLong,
          ),
        );
      }
      expect(scratch, List<int>.filled(207, 0xa5));
    });

    test('rejects encoded message and digest failures', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final signature = _decodeHex(_signatureHex);
      final scratch = Uint8List(207);

      final tamperedSignature = Uint8List.fromList(signature);
      tamperedSignature[255] ^= 0x01;
      try {
        verifyRsaPssSha384Signature(
          key,
          tamperedSignature,
          Uint8List.fromList(_messageDigest),
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha384SignatureError catch (error) {
        expect(error.kind, isA<Sha384SignatureEncodedMessage>());
      }

      final wrongDigest = Uint8List.fromList(_messageDigest);
      wrongDigest[47] ^= 0x01;
      try {
        verifyRsaPssSha384Signature(
          key,
          signature,
          wrongDigest,
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha384SignatureError catch (error) {
        expect(
          error.kind,
          const Sha384SignatureEncodedMessage(
            pss.Sha384HashMismatch(),
          ),
        );
      }
    });

    test('rejects wrong scratch length before scratch mutation', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final signature = _decodeHex(_signatureHex);
      final scratch = Uint8List.fromList(List<int>.filled(206, 0xa5));

      try {
        verifyRsaPssSha384Signature(
          key,
          signature,
          Uint8List.fromList(_messageDigest),
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha384SignatureError catch (error) {
        expect(
          error.kind,
          const Sha384SignatureEncodedMessage(
            pss.DataBlockScratchLengthMismatch(),
          ),
        );
      }
      expect(scratch, List<int>.filled(206, 0xa5));
    });

    test('validates limits and redacts failures', () {
      RsaPssSha384SignatureLimitsError zeroModulus;
      try {
        RsaPssSha384SignatureLimits(0, 256);
        fail('expected an error');
      } on RsaPssSha384SignatureLimitsError catch (error) {
        zeroModulus = error;
      }
      expect(
        zeroModulus.kind,
        const Sha384SignatureLimitsPublicOperation(
          op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
        ),
      );
      RsaPssSha384SignatureLimitsError smallMessage;
      try {
        RsaPssSha384SignatureLimits(256, 97);
        fail('expected an error');
      } on RsaPssSha384SignatureLimitsError catch (error) {
        smallMessage = error;
      }
      expect(
        smallMessage.kind,
        const Sha384SignatureLimitsEncodedMessage(
          pss.Sha384LimitsLayout(layout.MaximumEncodedMessageTooSmall()),
        ),
      );

      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final scratch = Uint8List.fromList(List<int>.filled(207, 0xa5));
      RsaPssSha384SignatureError error;
      try {
        verifyRsaPssSha384Signature(
          key,
          Uint8List.fromList(List<int>.filled(255, 0x7d)),
          Uint8List.fromList(_messageDigest),
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha384SignatureError catch (e) {
        error = e;
      }
      // Dart carries the reference `Display` text (single
      // rendering channel); the `{:?}` kind spellings ride
      // inside it, and the differential pins the struct-`Debug`
      // forms independently.
      expect(
        '$zeroModulus',
        'RSA-PSS SHA-384 signature limits error '
            'PublicOperation(ZeroMaximumModulusBytes)',
      );
      expect(
        '$smallMessage',
        'RSA-PSS SHA-384 signature limits error '
            'EncodedMessage(Layout(MaximumEncodedMessageTooSmall))',
      );
      expect(
        '$error',
        'RSA-PSS SHA-384 signature error '
            'PublicOperation(SignatureLengthMismatch)',
      );
      for (final rendered in [
        '$zeroModulus',
        '$smallMessage',
        '$error',
      ]) {
        expect(rendered.contains('207'), isFalse);
        expect(rendered.contains('255'), isFalse);
        expect(rendered.contains('97'), isFalse);
        expect(rendered.contains('0x7d'), isFalse);
      }
    });

    test('source exposes no private RSA operation', () {
      final source = File(
        'lib/src/rsa_pss_sha384_signature.dart',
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
