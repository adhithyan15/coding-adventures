/// Property tests for
/// `coding_adventures_rsa_pss_sha512_signature`, using the
/// in-lane `pbt` package: the limits boundary model and the
/// verify gate-order model over a tiny key. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_sha512/rsa_pss_sha512.dart' as pss;
import 'package:coding_adventures_rsa_pss_sha512_signature/rsa_pss_sha512_signature.dart';
import 'package:coding_adventures_rsa_public_operation/rsa_public_operation.dart'
    as op;
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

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

ValidatedRsaPublicKey _tinyKey() {
  final key = _sequence([
    _positiveInteger([0x01, 0xff]),
    _positiveInteger([0x03]),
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
  group('properties', () {
    test('limits boundary model over hostile ceilings', () {
      // Index pairs into the hostile ceiling tables below.
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(11)),
        Gen.integer(_b(0), _b(13)),
      );
      const modCeilings = [-2, -1, 0, 1, 2, 65, 66, 255, 256, 257, 512, 1024];
      const emCeilings = [
        -2,
        -1,
        0,
        1,
        2,
        128,
        129,
        130,
        131,
        255,
        256,
        257,
        512,
        1024
      ];
      _check(
        'limits model',
        checkProperty<(BigInt, BigInt)>(
          _b(14901),
          PbtOptions(numTests: 300, seed: _b(14901)),
          (rng) => gen.sample(rng),
          (t) {
            final maxMod = modCeilings[t.$1.toInt()];
            final maxEm = emCeilings[t.$2.toInt()];
            try {
              final limits = RsaPssSha512SignatureLimits(maxMod, maxEm);
              // Success needs a positive RSA ceiling and an
              // encoded-message ceiling holding hash + salt +
              // delimiter + trailer (64 + 64 + 2).
              if (maxMod < 1 || maxEm < 130) {
                return false;
              }
              return limits.maximumModulusBytes == maxMod &&
                  limits.maximumEncodedMessageBytes == maxEm;
            } on RsaPssSha512SignatureLimitsError catch (e) {
              // The RSA ceiling is validated first.
              if (maxMod <= 0) {
                return e.kind ==
                    const Sha512SignatureLimitsPublicOperation(
                      op.RsaPublicOperationLimitsErrorKind
                          .zeroMaximumModulusBytes,
                    );
              }
              if (maxEm <= 0) {
                return e.kind ==
                    const Sha512SignatureLimitsEncodedMessage(
                      pss.Sha512LimitsLayout(
                        layout.ZeroMaximumEncodedMessageBytes(),
                      ),
                    );
              }
              if (maxEm < 130) {
                return e.kind ==
                    const Sha512SignatureLimitsEncodedMessage(
                      pss.Sha512LimitsLayout(
                        layout.MaximumEncodedMessageTooSmall(),
                      ),
                    );
              }
              return false;
            }
          },
        ),
      );
    });

    test('verify gates digest then length then range', () {
      // (digest length, signature length, signature fill)
      // over the 2-octet tiny key.
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(4)),
        Gen.integer(_b(0), _b(4)),
        Gen.integer(_b(0), _b(65535)),
      );
      const digestLens = [0, 63, 64, 65, 80];
      const sigLens = [0, 1, 2, 3, 4];
      final key = _tinyKey();
      final limits = RsaPssSha512SignatureLimits(2, 130);
      _check(
        'gate order',
        checkProperty<(BigInt, BigInt, BigInt)>(
          _b(14902),
          PbtOptions(numTests: 300, seed: _b(14902)),
          (rng) => gen.sample(rng),
          (t) {
            final digestLen = digestLens[t.$1.toInt()];
            final sigLen = sigLens[t.$2.toInt()];
            final fill = t.$3.toInt();
            final digest = Uint8List.fromList(
              List<int>.generate(digestLen, (i) => (fill >> (8 * i)) & 0xff),
            );
            final signature = Uint8List.fromList(
              List<int>.generate(sigLen, (i) => (fill >> (8 * i)) & 0xff),
            );
            try {
              verifyRsaPssSha512Signature(
                key,
                signature,
                digest,
                Uint8List(0),
                limits,
              );
              // The tiny key derives emLen 1, below the 130-octet
              // PSS minimum, so no input verifies.
              return false;
            } on ArgumentError {
              return digestLen != pss.sha512DigestLength;
            } on RsaPssSha512SignatureError catch (e) {
              if (digestLen != pss.sha512DigestLength) {
                return false;
              }
              if (sigLen != 2) {
                return e.kind ==
                    const Sha512SignaturePublicOperation(
                      op.RsaPublicOperationErrorKind.signatureLengthMismatch,
                    );
              }
              final representative = (signature[0] << 8) | signature[1];
              if (representative >= 0x01ff) {
                return e.kind ==
                    const Sha512SignaturePublicOperation(
                      op.RsaPublicOperationErrorKind
                          .signatureRepresentativeOutOfRange,
                    );
              }
              // In range: the RSAVP1 output either trips the
              // 1-octet prefix check or dies in layout (emLen 1
              // < 130). Both are signature errors.
              return e.kind is Sha512SignatureNonzeroEncodedMessagePrefix ||
                  e.kind is Sha512SignatureEncodedMessage;
            }
          },
        ),
      );
    });
  });
}
