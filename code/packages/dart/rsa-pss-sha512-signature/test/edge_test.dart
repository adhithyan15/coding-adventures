/// Edge tests for
/// `coding_adventures_rsa_pss_sha512_signature`: exact
/// renderings, equality, limits-order, digest-length and
/// tiny-key boundaries.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_mgf1_sha512/rsa_pss_mgf1_sha512.dart'
    as mgf1;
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

Uint8List _tlv(int tag, List<int> value) =>
    Uint8List.fromList([tag, value.length, ...value]);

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

Uint8List _exponent(BigInt value) {
  var bytes = <int>[];
  var remaining = value;
  while (remaining > BigInt.zero) {
    bytes.insert(0, (remaining & BigInt.from(0xff)).toInt());
    remaining >>= 8;
  }
  if (bytes.isEmpty) {
    bytes = [0];
  }
  return _positiveInteger(bytes);
}

ValidatedRsaPublicKey _tinyKey() {
  // 9-bit modulus 0x01ff with exponent 3: emBits = 8, so
  // emLen = 1 and the first of the 2 RSAVP1 octets is prefix.
  final key = _sequence([
    _positiveInteger([0x01, 0xff]),
    _exponent(BigInt.from(3)),
  ]);
  final algorithm = _sequence([
    _tlv(0x06, _rsaOidDer),
    Uint8List.fromList([0x05, 0x00]),
  ]);
  final encoded = _sequence([
    algorithm,
    _tlv(0x03, [0, ...key])
  ]);
  final outer = Asn1Decoder();
  return validateRsaPublicKey(
    decodeX509SubjectPublicKeyInfo(outer, outer.decodeExact(encoded)),
    RsaPublicKeyPolicy(9, 9, [BigInt.from(3)]),
    Asn1Limits(),
  );
}

void main() {
  group('edges', () {
    test('limits render the composed derived Debug', () {
      expect(
        '${RsaPssSha512SignatureLimits(256, 256)}',
        'RsaPssSha512SignatureLimits { '
            'public_operation: RsaPublicOperationLimits { '
            'maximum_modulus_bytes: 256 }, '
            'encoded_message: RsaPssSha512Limits { '
            'layout: RsaPssEncodedMessageLayoutPolicy { '
            'hash_length: 64, salt_length: 64, '
            'maximum_encoded_message_bytes: 256, '
            'minimum_encoded_message_bytes: 130 }, '
            'mask_generation: Mgf1Sha512Limits { '
            'maximum_mask_bytes: 256 } } }',
      );
      final limits = RsaPssSha512SignatureLimits(257, 130);
      expect(limits.maximumModulusBytes, 257);
      expect(limits.maximumEncodedMessageBytes, 130);
    });

    test('limits errors render every nested spelling', () {
      final cases = <RsaPssSha512SignatureLimitsErrorKind, String>{
        const Sha512SignatureLimitsPublicOperation(
          op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
        ): 'PublicOperation(ZeroMaximumModulusBytes)',
        const Sha512SignatureLimitsEncodedMessage(
          pss.Sha512LimitsLayout(layout.ZeroHashLength()),
        ): 'EncodedMessage(Layout(ZeroHashLength))',
        const Sha512SignatureLimitsEncodedMessage(
          pss.Sha512LimitsLayout(layout.ZeroMaximumEncodedMessageBytes()),
        ): 'EncodedMessage(Layout(ZeroMaximumEncodedMessageBytes))',
        const Sha512SignatureLimitsEncodedMessage(
          pss.Sha512LimitsLayout(layout.LengthOverflow()),
        ): 'EncodedMessage(Layout(LengthOverflow))',
        const Sha512SignatureLimitsEncodedMessage(
          pss.Sha512LimitsLayout(layout.MaximumEncodedMessageTooSmall()),
        ): 'EncodedMessage(Layout(MaximumEncodedMessageTooSmall))',
        const Sha512SignatureLimitsEncodedMessage(
          pss.Sha512LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()),
        ): 'EncodedMessage(MaskGeneration(ZeroMaximumMaskBytes))',
        const Sha512SignatureLimitsEncodedMessage(
          pss.Sha512LimitsMaskGeneration(mgf1.MaximumMaskTooLong()),
        ): 'EncodedMessage(MaskGeneration(MaximumMaskTooLong))',
      };
      cases.forEach((kind, debug) {
        expect(
          '${RsaPssSha512SignatureLimitsError(kind)}',
          'RSA-PSS SHA-512 signature limits error $debug',
        );
      });
    });

    test('errors render every nested spelling', () {
      final cases = <RsaPssSha512SignatureErrorKind, String>{
        const Sha512SignaturePublicOperation(
          op.RsaPublicOperationErrorKind.modulusTooLong,
        ): 'PublicOperation(ModulusTooLong)',
        const Sha512SignaturePublicOperation(
          op.RsaPublicOperationErrorKind.signatureLengthMismatch,
        ): 'PublicOperation(SignatureLengthMismatch)',
        const Sha512SignaturePublicOperation(
          op.RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange,
        ): 'PublicOperation(SignatureRepresentativeOutOfRange)',
        const Sha512SignatureNonzeroEncodedMessagePrefix():
            'NonzeroEncodedMessagePrefix',
        const Sha512SignatureEncodedMessage(
          pss.Sha512Layout(layout.EncodedMessageTooLongForPolicy()),
        ): 'EncodedMessage(Layout(EncodedMessageTooLongForPolicy))',
        const Sha512SignatureEncodedMessage(
          pss.Sha512Layout(layout.ZeroEncodedMessageBits()),
        ): 'EncodedMessage(Layout(ZeroEncodedMessageBits))',
        const Sha512SignatureEncodedMessage(
          pss.Sha512Layout(layout.EncodedMessageLengthMismatch()),
        ): 'EncodedMessage(Layout(EncodedMessageLengthMismatch))',
        const Sha512SignatureEncodedMessage(
          pss.Sha512Layout(layout.EncodedMessageTooShortForParameters()),
        ): 'EncodedMessage(Layout(EncodedMessageTooShortForParameters))',
        const Sha512SignatureEncodedMessage(
          pss.Sha512Layout(layout.InvalidTrailerField()),
        ): 'EncodedMessage(Layout(InvalidTrailerField))',
        const Sha512SignatureEncodedMessage(
          pss.Sha512Layout(layout.NonzeroUnusedHighBits()),
        ): 'EncodedMessage(Layout(NonzeroUnusedHighBits))',
        const Sha512SignatureEncodedMessage(
          pss.DataBlockScratchLengthMismatch(),
        ): 'EncodedMessage(DataBlockScratchLengthMismatch)',
        const Sha512SignatureEncodedMessage(
          pss.Sha512MaskGeneration(mgf1.MaskTooLongForPolicy()),
        ): 'EncodedMessage(MaskGeneration(MaskTooLongForPolicy))',
        const Sha512SignatureEncodedMessage(
          pss.Sha512InvalidPadding(),
        ): 'EncodedMessage(InvalidPadding)',
        const Sha512SignatureEncodedMessage(
          pss.Sha512InvalidDelimiter(),
        ): 'EncodedMessage(InvalidDelimiter)',
        const Sha512SignatureEncodedMessage(
          pss.Sha512HashMismatch(),
        ): 'EncodedMessage(HashMismatch)',
      };
      cases.forEach((kind, debug) {
        expect(
          '${RsaPssSha512SignatureError(kind)}',
          'RSA-PSS SHA-512 signature error $debug',
        );
      });
    });

    test('limits and errors compare by value', () {
      expect(
        RsaPssSha512SignatureLimits(256, 256),
        RsaPssSha512SignatureLimits(256, 256),
      );
      expect(
        RsaPssSha512SignatureLimits(256, 256).hashCode,
        RsaPssSha512SignatureLimits(256, 256).hashCode,
      );
      expect(
        RsaPssSha512SignatureLimits(256, 256) ==
            RsaPssSha512SignatureLimits(255, 256),
        isFalse,
      );
      expect(
        RsaPssSha512SignatureLimits(256, 256) ==
            RsaPssSha512SignatureLimits(256, 257),
        isFalse,
      );
      expect(RsaPssSha512SignatureLimits(256, 256) == 'not limits', isFalse);

      const limitsError = RsaPssSha512SignatureLimitsError(
        Sha512SignatureLimitsPublicOperation(
          op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
        ),
      );
      expect(limitsError, limitsError);
      expect(
        limitsError,
        const RsaPssSha512SignatureLimitsError(
          Sha512SignatureLimitsPublicOperation(
            op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
          ),
        ),
      );
      expect(
        limitsError.hashCode,
        const RsaPssSha512SignatureLimitsError(
          Sha512SignatureLimitsPublicOperation(
            op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
          ),
        ).hashCode,
      );
      expect(
        limitsError ==
            const RsaPssSha512SignatureLimitsError(
              Sha512SignatureLimitsEncodedMessage(
                pss.Sha512LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()),
              ),
            ),
        isFalse,
      );
      expect(limitsError == 'not an error', isFalse);
      expect(
        const Sha512SignatureLimitsPublicOperation(
              op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
            ) ==
            const Sha512SignatureLimitsEncodedMessage(
              pss.Sha512LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()),
            ),
        isFalse,
      );

      const error = RsaPssSha512SignatureError(
        Sha512SignatureNonzeroEncodedMessagePrefix(),
      );
      expect(
        error,
        const RsaPssSha512SignatureError(
          Sha512SignatureNonzeroEncodedMessagePrefix(),
        ),
      );
      expect(
        error.hashCode,
        const RsaPssSha512SignatureError(
          Sha512SignatureNonzeroEncodedMessagePrefix(),
        ).hashCode,
      );
      expect(
        error ==
            const RsaPssSha512SignatureError(
              Sha512SignatureEncodedMessage(pss.Sha512HashMismatch()),
            ),
        isFalse,
      );
      expect(
        const Sha512SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.modulusTooLong,
            ) ==
            const Sha512SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.signatureLengthMismatch,
            ),
        isFalse,
      );
      expect(
        const Sha512SignatureEncodedMessage(pss.Sha512HashMismatch()) ==
            const Sha512SignatureEncodedMessage(pss.Sha512InvalidPadding()),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
    });

    test('limits validate the RSA ceiling first', () {
      // Both ceilings invalid: the RSA failure wins, exactly as
      // in the reference's sequential validation.
      try {
        RsaPssSha512SignatureLimits(0, 0);
        fail('expected an error');
      } on RsaPssSha512SignatureLimitsError catch (error) {
        expect(
          error.kind,
          const Sha512SignatureLimitsPublicOperation(
            op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
          ),
        );
      }
      // Negative inputs are unrepresentable as the reference
      // `usize`: each joins its own zero channel.
      try {
        RsaPssSha512SignatureLimits(-3, 256);
        fail('expected an error');
      } on RsaPssSha512SignatureLimitsError catch (error) {
        expect(
          error.kind,
          const Sha512SignatureLimitsPublicOperation(
            op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
          ),
        );
      }
      try {
        RsaPssSha512SignatureLimits(256, -3);
        fail('expected an error');
      } on RsaPssSha512SignatureLimitsError catch (error) {
        expect(
          error.kind,
          const Sha512SignatureLimitsEncodedMessage(
            pss.Sha512LimitsLayout(layout.ZeroMaximumEncodedMessageBytes()),
          ),
        );
      }
    });

    test('wrong digest lengths throw ArgumentError', () {
      final key = _tinyKey();
      final limits = RsaPssSha512SignatureLimits(2, 130);
      for (final length in [0, 63, 65, 80]) {
        try {
          verifyRsaPssSha512Signature(
            key,
            Uint8List(2),
            Uint8List(length),
            Uint8List(0),
            limits,
          );
          fail('expected an error');
        } on ArgumentError catch (error) {
          expect(error.name, 'expectedMessageDigest');
        }
      }
    });

    test('tiny odd-bit key maps the out-of-range channel', () {
      final key = _tinyKey();
      final limits = RsaPssSha512SignatureLimits(2, 130);
      // The signature representative n itself is out of range.
      try {
        verifyRsaPssSha512Signature(
          key,
          Uint8List.fromList([0x01, 0xff]),
          Uint8List(64),
          Uint8List(0),
          limits,
        );
        fail('expected an error');
      } on RsaPssSha512SignatureError catch (error) {
        expect(
          error.kind,
          const Sha512SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange,
          ),
        );
      }
      // 7^3 mod 511 = 343 = 0x0157: the top octet sits
      // outside the 1-octet EM, so the prefix check fires.
      try {
        verifyRsaPssSha512Signature(
          key,
          Uint8List.fromList([0x00, 0x07]),
          Uint8List(64),
          Uint8List(0),
          limits,
        );
        fail('expected an error');
      } on RsaPssSha512SignatureError catch (error) {
        expect(
          error.kind,
          const Sha512SignatureNonzeroEncodedMessagePrefix(),
        );
      }
    });
  });
}
