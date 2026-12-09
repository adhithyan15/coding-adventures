/// Behavioral mirrors of the Rust
/// `rsa_pss_sha512_signature` test suite: each `test` below
/// matches one `#[test]` in
/// `tests/rsa_pss_sha512_signature.rs`, plus a source-hygiene
/// guard proving the port exposes no private RSA operation.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_sha512/rsa_pss_sha512.dart' as pss;
import 'package:coding_adventures_rsa_pss_sha512_signature/rsa_pss_sha512_signature.dart';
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
  0xdd,
  0xaf,
  0x35,
  0xa1,
  0x93,
  0x61,
  0x7a,
  0xba,
  0xcc,
  0x41,
  0x73,
  0x49,
  0xae,
  0x20,
  0x41,
  0x31,
  0x12,
  0xe6,
  0xfa,
  0x4e,
  0x89,
  0xa9,
  0x7e,
  0xa2,
  0x0a,
  0x9e,
  0xee,
  0xe6,
  0x4b,
  0x55,
  0xd3,
  0x9a,
  0x21,
  0x92,
  0x99,
  0x2a,
  0x27,
  0x4f,
  0xc1,
  0xa8,
  0x36,
  0xba,
  0x3c,
  0x23,
  0xa3,
  0xfe,
  0xeb,
  0xbd,
  0x45,
  0x4d,
  0x44,
  0x23,
  0x64,
  0x3c,
  0xe8,
  0x0e,
  0x2a,
  0x9a,
  0xc9,
  0x4f,
  0xa5,
  0x4c,
  0xa4,
  0x9f,
];

// Generated and independently verified with OpenSSL 3.6.3.
const String _publicKeySpkiHex =
    '30820122300d06092a864886f70d01010105000382010f003082010a0282010100'
    'bde0b2abcbbc66461d6e51bb3ece6f6cd7b73a1bcb3dba7821da304d53971642'
    '22381f9e8f2f22a6462deafbfffc986563341f4f0001a8817a5068a80244f43c'
    '796cbd3e0d399673b085ff0762be16d8efba264f072ce155b282cb9858c46caf'
    'c62fc54a6f810496377a6727857d444d9d89ee4ad046d3c48d208b6c73a950ac'
    '537a79c4225dd2bdfe160d99a52fbbc46daf0d566a77760a1c68eab100e1f239'
    '187a54ab977f210bb0e841d282532100ccaf37fd2e49be355be0f14eeb67bf5b'
    'bccbbc8ee623e7e02617eec9e2f9c7cd36729822cf6ec7104dcc67765c024e1a'
    '6492a650a5e61f471e3efa5e74b9c09a4f0c82304c14c190616387b0ddfb7f87'
    '0203010001';

const String _signatureHex =
    '154ea21898e84ffb4fbf03053e7bb2d18a2cd18ac068811faca6a553ce2b1f35'
    '52b5bfe3d75bf97fdff3216e9016c8f116b8646886d9e3a6c2e8ff277f4ba251'
    '1ba8c3ebafe8ac3cac0538be9dceef1c1c1d3a87ba2646d013dcfc152ad1ef5b'
    '10f5d190bddd3db4d175db239e91603d60323bb259e376c454113c134c6b7fe2'
    'e1909ad54540ce2fcb1dc3ebded6249c6d88f1b068b71fb7ab94f29f2bbc43fd'
    'cac67dd6760c821de2a9e7858492b99fbb96c95c8d446de5e109965012f0890f'
    '2adf636891e8f40b428de083b3f018f84d18a4240fbc18ee008d23eb7134fd7'
    'aff3795d68f25873707b333f0346f50464ad2316f719ae28fadeec45d91fb4275';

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

RsaPssSha512SignatureLimits _limits() => RsaPssSha512SignatureLimits(256, 256);

void main() {
  group('mirrors', () {
    test('verifies independent signature and binds exact inputs', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final signature = _decodeHex(_signatureHex);
      final scratch = Uint8List.fromList(List<int>.filled(191, 0xa5));

      final verified = verifyRsaPssSha512Signature(
        key,
        signature,
        Uint8List.fromList(_messageDigest),
        scratch,
        _limits(),
      );

      expect(verified.publicKey.modulus, key.modulus);
      expect(verified.signature, signature);
      expect(verified.messageDigest, _messageDigest);
      expect('$verified', 'VerifiedRsaPssSha512Signature');
      expect(scratch.sublist(0, 126), List<int>.filled(126, 0));
      expect(scratch[126], 0x01);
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
      final scratch = Uint8List.fromList(List<int>.filled(191, 0xa5));

      try {
        verifyRsaPssSha512Signature(
          key,
          signature,
          Uint8List.fromList(_messageDigest),
          scratch,
          RsaPssSha512SignatureLimits(257, 256),
        );
        fail('expected an error');
      } on RsaPssSha512SignatureError catch (error) {
        expect(
          error.kind,
          const Sha512SignatureNonzeroEncodedMessagePrefix(),
        );
      }
      expect(scratch, List<int>.filled(191, 0xa5));
    });

    test('rejects public operation failures before scratch mutation', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final signature = _decodeHex(_signatureHex);

      final scratch = Uint8List.fromList(List<int>.filled(191, 0xa5));
      try {
        verifyRsaPssSha512Signature(
          key,
          Uint8List.sublistView(signature, 0, 255),
          Uint8List.fromList(_messageDigest),
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha512SignatureError catch (error) {
        expect(
          error.kind,
          const Sha512SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.signatureLengthMismatch,
          ),
        );
      }
      expect(scratch, List<int>.filled(191, 0xa5));

      final smallLimits = RsaPssSha512SignatureLimits(255, 256);
      try {
        verifyRsaPssSha512Signature(
          key,
          signature,
          Uint8List.fromList(_messageDigest),
          scratch,
          smallLimits,
        );
        fail('expected an error');
      } on RsaPssSha512SignatureError catch (error) {
        expect(
          error.kind,
          const Sha512SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.modulusTooLong,
          ),
        );
      }
      expect(scratch, List<int>.filled(191, 0xa5));
    });

    test('rejects encoded message and digest failures', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final signature = _decodeHex(_signatureHex);
      final scratch = Uint8List(191);

      final tamperedSignature = Uint8List.fromList(signature);
      tamperedSignature[255] ^= 0x01;
      try {
        verifyRsaPssSha512Signature(
          key,
          tamperedSignature,
          Uint8List.fromList(_messageDigest),
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha512SignatureError catch (error) {
        expect(error.kind, isA<Sha512SignatureEncodedMessage>());
      }

      final wrongDigest = Uint8List.fromList(_messageDigest);
      wrongDigest[63] ^= 0x01;
      try {
        verifyRsaPssSha512Signature(
          key,
          signature,
          wrongDigest,
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha512SignatureError catch (error) {
        expect(
          error.kind,
          const Sha512SignatureEncodedMessage(
            pss.Sha512HashMismatch(),
          ),
        );
      }
    });

    test('rejects wrong scratch length before scratch mutation', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final signature = _decodeHex(_signatureHex);
      final scratch = Uint8List.fromList(List<int>.filled(190, 0xa5));

      try {
        verifyRsaPssSha512Signature(
          key,
          signature,
          Uint8List.fromList(_messageDigest),
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha512SignatureError catch (error) {
        expect(
          error.kind,
          const Sha512SignatureEncodedMessage(
            pss.DataBlockScratchLengthMismatch(),
          ),
        );
      }
      expect(scratch, List<int>.filled(190, 0xa5));
    });

    test('validates limits and redacts failures', () {
      RsaPssSha512SignatureLimitsError zeroModulus;
      try {
        RsaPssSha512SignatureLimits(0, 256);
        fail('expected an error');
      } on RsaPssSha512SignatureLimitsError catch (error) {
        zeroModulus = error;
      }
      expect(
        zeroModulus.kind,
        const Sha512SignatureLimitsPublicOperation(
          op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
        ),
      );
      RsaPssSha512SignatureLimitsError smallMessage;
      try {
        RsaPssSha512SignatureLimits(256, 129);
        fail('expected an error');
      } on RsaPssSha512SignatureLimitsError catch (error) {
        smallMessage = error;
      }
      expect(
        smallMessage.kind,
        const Sha512SignatureLimitsEncodedMessage(
          pss.Sha512LimitsLayout(layout.MaximumEncodedMessageTooSmall()),
        ),
      );

      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey, 2048);
      final scratch = Uint8List.fromList(List<int>.filled(191, 0xa5));
      RsaPssSha512SignatureError error;
      try {
        verifyRsaPssSha512Signature(
          key,
          Uint8List.fromList(List<int>.filled(255, 0x7d)),
          Uint8List.fromList(_messageDigest),
          scratch,
          _limits(),
        );
        fail('expected an error');
      } on RsaPssSha512SignatureError catch (e) {
        error = e;
      }
      // Dart carries the reference `Display` text (single
      // rendering channel); the `{:?}` kind spellings ride
      // inside it, and the differential pins the struct-`Debug`
      // forms independently.
      expect(
        '$zeroModulus',
        'RSA-PSS SHA-512 signature limits error '
            'PublicOperation(ZeroMaximumModulusBytes)',
      );
      expect(
        '$smallMessage',
        'RSA-PSS SHA-512 signature limits error '
            'EncodedMessage(Layout(MaximumEncodedMessageTooSmall))',
      );
      expect(
        '$error',
        'RSA-PSS SHA-512 signature error '
            'PublicOperation(SignatureLengthMismatch)',
      );
      for (final rendered in [
        '$zeroModulus',
        '$smallMessage',
        '$error',
      ]) {
        expect(rendered.contains('191'), isFalse);
        expect(rendered.contains('255'), isFalse);
        expect(rendered.contains('129'), isFalse);
        expect(rendered.contains('0x7d'), isFalse);
      }
    });

    test('source exposes no private RSA operation', () {
      final source = File(
        'lib/src/rsa_pss_sha512_signature.dart',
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
