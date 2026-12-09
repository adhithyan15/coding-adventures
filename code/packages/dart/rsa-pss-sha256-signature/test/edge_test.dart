/// Edge tests for
/// `coding_adventures_rsa_pss_sha256_signature`: exact
/// renderings, equality, limits-order, digest-length and
/// tiny-key boundaries.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_mgf1_sha256/rsa_pss_mgf1_sha256.dart'
    as mgf1;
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
        '${RsaPssSha256SignatureLimits(256, 256)}',
        'RsaPssSha256SignatureLimits { '
            'public_operation: RsaPublicOperationLimits { '
            'maximum_modulus_bytes: 256 }, '
            'encoded_message: RsaPssSha256Limits { '
            'layout: RsaPssEncodedMessageLayoutPolicy { '
            'hash_length: 32, salt_length: 32, '
            'maximum_encoded_message_bytes: 256, '
            'minimum_encoded_message_bytes: 66 }, '
            'mask_generation: Mgf1Sha256Limits { '
            'maximum_mask_bytes: 256 } } }',
      );
      final limits = RsaPssSha256SignatureLimits(257, 66);
      expect(limits.maximumModulusBytes, 257);
      expect(limits.maximumEncodedMessageBytes, 66);
    });

    test('limits errors render every nested spelling', () {
      final cases = <RsaPssSha256SignatureLimitsErrorKind, String>{
        const Sha256SignatureLimitsPublicOperation(
          op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
        ): 'PublicOperation(ZeroMaximumModulusBytes)',
        const Sha256SignatureLimitsEncodedMessage(
          pss.Sha256LimitsLayout(layout.ZeroHashLength()),
        ): 'EncodedMessage(Layout(ZeroHashLength))',
        const Sha256SignatureLimitsEncodedMessage(
          pss.Sha256LimitsLayout(layout.ZeroMaximumEncodedMessageBytes()),
        ): 'EncodedMessage(Layout(ZeroMaximumEncodedMessageBytes))',
        const Sha256SignatureLimitsEncodedMessage(
          pss.Sha256LimitsLayout(layout.LengthOverflow()),
        ): 'EncodedMessage(Layout(LengthOverflow))',
        const Sha256SignatureLimitsEncodedMessage(
          pss.Sha256LimitsLayout(layout.MaximumEncodedMessageTooSmall()),
        ): 'EncodedMessage(Layout(MaximumEncodedMessageTooSmall))',
        const Sha256SignatureLimitsEncodedMessage(
          pss.Sha256LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()),
        ): 'EncodedMessage(MaskGeneration(ZeroMaximumMaskBytes))',
        const Sha256SignatureLimitsEncodedMessage(
          pss.Sha256LimitsMaskGeneration(mgf1.MaximumMaskTooLong()),
        ): 'EncodedMessage(MaskGeneration(MaximumMaskTooLong))',
      };
      cases.forEach((kind, debug) {
        expect(
          '${RsaPssSha256SignatureLimitsError(kind)}',
          'RSA-PSS SHA-256 signature limits error $debug',
        );
      });
    });

    test('errors render every nested spelling', () {
      final cases = <RsaPssSha256SignatureErrorKind, String>{
        const Sha256SignaturePublicOperation(
          op.RsaPublicOperationErrorKind.modulusTooLong,
        ): 'PublicOperation(ModulusTooLong)',
        const Sha256SignaturePublicOperation(
          op.RsaPublicOperationErrorKind.signatureLengthMismatch,
        ): 'PublicOperation(SignatureLengthMismatch)',
        const Sha256SignaturePublicOperation(
          op.RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange,
        ): 'PublicOperation(SignatureRepresentativeOutOfRange)',
        const Sha256SignatureNonzeroEncodedMessagePrefix():
            'NonzeroEncodedMessagePrefix',
        const Sha256SignatureEncodedMessage(
          pss.Sha256Layout(layout.EncodedMessageTooLongForPolicy()),
        ): 'EncodedMessage(Layout(EncodedMessageTooLongForPolicy))',
        const Sha256SignatureEncodedMessage(
          pss.Sha256Layout(layout.ZeroEncodedMessageBits()),
        ): 'EncodedMessage(Layout(ZeroEncodedMessageBits))',
        const Sha256SignatureEncodedMessage(
          pss.Sha256Layout(layout.EncodedMessageLengthMismatch()),
        ): 'EncodedMessage(Layout(EncodedMessageLengthMismatch))',
        const Sha256SignatureEncodedMessage(
          pss.Sha256Layout(layout.EncodedMessageTooShortForParameters()),
        ): 'EncodedMessage(Layout(EncodedMessageTooShortForParameters))',
        const Sha256SignatureEncodedMessage(
          pss.Sha256Layout(layout.InvalidTrailerField()),
        ): 'EncodedMessage(Layout(InvalidTrailerField))',
        const Sha256SignatureEncodedMessage(
          pss.Sha256Layout(layout.NonzeroUnusedHighBits()),
        ): 'EncodedMessage(Layout(NonzeroUnusedHighBits))',
        const Sha256SignatureEncodedMessage(
          pss.DataBlockScratchLengthMismatch(),
        ): 'EncodedMessage(DataBlockScratchLengthMismatch)',
        const Sha256SignatureEncodedMessage(
          pss.Sha256MaskGeneration(mgf1.MaskTooLongForPolicy()),
        ): 'EncodedMessage(MaskGeneration(MaskTooLongForPolicy))',
        const Sha256SignatureEncodedMessage(
          pss.Sha256InvalidPadding(),
        ): 'EncodedMessage(InvalidPadding)',
        const Sha256SignatureEncodedMessage(
          pss.Sha256InvalidDelimiter(),
        ): 'EncodedMessage(InvalidDelimiter)',
        const Sha256SignatureEncodedMessage(
          pss.Sha256HashMismatch(),
        ): 'EncodedMessage(HashMismatch)',
      };
      cases.forEach((kind, debug) {
        expect(
          '${RsaPssSha256SignatureError(kind)}',
          'RSA-PSS SHA-256 signature error $debug',
        );
      });
    });

    test('limits and errors compare by value', () {
      expect(
        RsaPssSha256SignatureLimits(256, 256),
        RsaPssSha256SignatureLimits(256, 256),
      );
      expect(
        RsaPssSha256SignatureLimits(256, 256).hashCode,
        RsaPssSha256SignatureLimits(256, 256).hashCode,
      );
      expect(
        RsaPssSha256SignatureLimits(256, 256) ==
            RsaPssSha256SignatureLimits(255, 256),
        isFalse,
      );
      expect(
        RsaPssSha256SignatureLimits(256, 256) ==
            RsaPssSha256SignatureLimits(256, 257),
        isFalse,
      );
      expect(RsaPssSha256SignatureLimits(256, 256) == 'not limits', isFalse);

      const limitsError = RsaPssSha256SignatureLimitsError(
        Sha256SignatureLimitsPublicOperation(
          op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
        ),
      );
      expect(limitsError, limitsError);
      expect(
        limitsError,
        const RsaPssSha256SignatureLimitsError(
          Sha256SignatureLimitsPublicOperation(
            op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
          ),
        ),
      );
      expect(
        limitsError.hashCode,
        const RsaPssSha256SignatureLimitsError(
          Sha256SignatureLimitsPublicOperation(
            op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
          ),
        ).hashCode,
      );
      expect(
        limitsError ==
            const RsaPssSha256SignatureLimitsError(
              Sha256SignatureLimitsEncodedMessage(
                pss.Sha256LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()),
              ),
            ),
        isFalse,
      );
      expect(limitsError == 'not an error', isFalse);
      expect(
        const Sha256SignatureLimitsPublicOperation(
              op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
            ) ==
            const Sha256SignatureLimitsEncodedMessage(
              pss.Sha256LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()),
            ),
        isFalse,
      );

      const error = RsaPssSha256SignatureError(
        Sha256SignatureNonzeroEncodedMessagePrefix(),
      );
      expect(
        error,
        const RsaPssSha256SignatureError(
          Sha256SignatureNonzeroEncodedMessagePrefix(),
        ),
      );
      expect(
        error.hashCode,
        const RsaPssSha256SignatureError(
          Sha256SignatureNonzeroEncodedMessagePrefix(),
        ).hashCode,
      );
      expect(
        error ==
            const RsaPssSha256SignatureError(
              Sha256SignatureEncodedMessage(pss.Sha256HashMismatch()),
            ),
        isFalse,
      );
      expect(
        const Sha256SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.modulusTooLong,
            ) ==
            const Sha256SignaturePublicOperation(
              op.RsaPublicOperationErrorKind.signatureLengthMismatch,
            ),
        isFalse,
      );
      expect(
        const Sha256SignatureEncodedMessage(pss.Sha256HashMismatch()) ==
            const Sha256SignatureEncodedMessage(pss.Sha256InvalidPadding()),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
    });

    test('limits validate the RSA ceiling first', () {
      // Both ceilings invalid: the RSA failure wins, exactly as
      // in the reference's sequential validation.
      try {
        RsaPssSha256SignatureLimits(0, 0);
        fail('expected an error');
      } on RsaPssSha256SignatureLimitsError catch (error) {
        expect(
          error.kind,
          const Sha256SignatureLimitsPublicOperation(
            op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
          ),
        );
      }
      // Negative inputs are unrepresentable as the reference
      // `usize`: each joins its own zero channel.
      try {
        RsaPssSha256SignatureLimits(-3, 256);
        fail('expected an error');
      } on RsaPssSha256SignatureLimitsError catch (error) {
        expect(
          error.kind,
          const Sha256SignatureLimitsPublicOperation(
            op.RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
          ),
        );
      }
      try {
        RsaPssSha256SignatureLimits(256, -3);
        fail('expected an error');
      } on RsaPssSha256SignatureLimitsError catch (error) {
        expect(
          error.kind,
          const Sha256SignatureLimitsEncodedMessage(
            pss.Sha256LimitsLayout(layout.ZeroMaximumEncodedMessageBytes()),
          ),
        );
      }
    });

    test('wrong digest lengths throw ArgumentError', () {
      final key = _tinyKey();
      final limits = RsaPssSha256SignatureLimits(2, 66);
      for (final length in [0, 31, 33, 64]) {
        try {
          verifyRsaPssSha256Signature(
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
      final limits = RsaPssSha256SignatureLimits(2, 66);
      // The signature representative n itself is out of range.
      try {
        verifyRsaPssSha256Signature(
          key,
          Uint8List.fromList([0x01, 0xff]),
          Uint8List(32),
          Uint8List(0),
          limits,
        );
        fail('expected an error');
      } on RsaPssSha256SignatureError catch (error) {
        expect(
          error.kind,
          const Sha256SignaturePublicOperation(
            op.RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange,
          ),
        );
      }
      // 7^3 mod 511 = 343 = 0x0157: the top octet sits
      // outside the 1-octet EM, so the prefix check fires.
      try {
        verifyRsaPssSha256Signature(
          key,
          Uint8List.fromList([0x00, 0x07]),
          Uint8List(32),
          Uint8List(0),
          limits,
        );
        fail('expected an error');
      } on RsaPssSha256SignatureError catch (error) {
        expect(
          error.kind,
          const Sha256SignatureNonzeroEncodedMessagePrefix(),
        );
      }
    });
  });
}
