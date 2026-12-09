/// Property tests for
/// `coding_adventures_x509_subject_public_key_info`, using
/// the in-lane `pbt` package: round-trip shape, error
/// determinism, and redaction — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _sequence(List<Uint8List> fields) {
  final valueLength = fields.fold(0, (n, f) => n + f.length);
  return Uint8List.fromList([
    0x30,
    valueLength,
    for (final field in fields) ...field,
  ]);
}

Gen<Uint8List> _bytesGen(int maxLen) => Gen(
      (rng) => Uint8List.fromList(
        Gen.bytes(0, maxLen).sample(rng),
      ),
    );

void main() {
  group('properties', () {
    test('decoding is deterministic over hostile inputs', () {
      final gen = Gen.tuple2(_bytesGen(48), Gen.integer(_b(0), _b(3)));
      _check(
        'determinism',
        checkProperty<(Uint8List, BigInt)>(
          _b(14401),
          PbtOptions(numTests: 400, seed: _b(14401)),
          (rng) => gen.sample(rng),
          (t) {
            String run() {
              try {
                final decoder = Asn1Decoder();
                final element = decoder.decodeExact(t.$1);
                final value = decodeX509SubjectPublicKeyInfo(
                  decoder,
                  element,
                );
                return 'ok:${value.contents.length}:'
                    '${value.subjectPublicKey.bitLength}';
              } on X509SubjectPublicKeyInfoError catch (e) {
                return 'err:$e';
              } on Asn1Exception catch (e) {
                return 'asn1:$e';
              }
            }

            return run() == run();
          },
        ),
      );
    });

    test('valid shapes expose borrowed contents', () {
      final gen = Gen.tuple2(_bytesGen(24), Gen.integer(_b(0), _b(7)));
      _check(
        'borrowed shape',
        checkProperty<(Uint8List, BigInt)>(
          _b(14402),
          PbtOptions(numTests: 400, seed: _b(14402)),
          (rng) => gen.sample(rng),
          (t) {
            // Empty keys require a zero unused count.
            final unusedBits = t.$1.isEmpty ? 0 : t.$2.toInt();
            // Canonical key bytes for nonzero unused counts.
            final keyBytes = Uint8List.fromList(t.$1);
            if (keyBytes.isNotEmpty && unusedBits != 0) {
              keyBytes[keyBytes.length - 1] &= 0xff << unusedBits;
            }
            final oid = Uint8List.fromList(
              [0x06, 9, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01],
            );
            final algorithm = _sequence([oid]);
            final key = Uint8List.fromList([
              0x03,
              keyBytes.length + 1,
              unusedBits,
              ...keyBytes,
            ]);
            final encoded = _sequence([algorithm, key]);
            final decoder = Asn1Decoder();
            final value = decodeX509SubjectPublicKeyInfo(
              decoder,
              decoder.decodeExact(encoded),
            );
            if (value.contents.length != encoded.length - 2) {
              return false;
            }
            if (value.subjectPublicKey.unusedBits != unusedBits) {
              return false;
            }
            if (value.subjectPublicKey.bitLength !=
                keyBytes.length * 8 - unusedBits) {
              return false;
            }
            for (var i = 0; i < keyBytes.length; i++) {
              if (value.subjectPublicKey.bytes[i] != keyBytes[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('error renderings keep the category grammar', () {
      final gen = _bytesGen(48);
      // Category words plus one decimal offset: source bytes
      // cannot appear in this grammar.
      final grammar = RegExp(
        r'^X\.509 subject public key info error '
        r'[A-Za-z]+(\([A-Za-z]+(\([A-Za-z]+\))?\))? at byte \d+$',
      );
      _check(
        'redaction',
        checkProperty<Uint8List>(
          _b(14403),
          PbtOptions(numTests: 400, seed: _b(14403)),
          (rng) => gen.sample(rng),
          (input) {
            try {
              final decoder = Asn1Decoder();
              decodeX509SubjectPublicKeyInfo(
                decoder,
                decoder.decodeExact(input),
              );
              return true;
            } on X509SubjectPublicKeyInfoError catch (e) {
              final render = '$e';
              if (!grammar.hasMatch(render)) {
                return false;
              }
              final offset = int.parse(render.split(' ').last);
              return offset >= 0 && offset <= input.length;
            } on Asn1Exception {
              return true;
            }
          },
        ),
      );
    });
  });
}
