/// Property tests for
/// `coding_adventures_tls13_certificate_verify_input`,
/// using the in-lane `pbt` package: the layout model over
/// hostile lengths and fills, plus determinism. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_certificate_verify_input/tls13_certificate_verify_input.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

bool _layoutHolds(
  CertificateVerifyRole role,
  TranscriptHashAlgorithm algorithm,
  Uint8List hash,
  Uint8List output,
  CertificateVerifyInput input,
) {
  final bytes = input.asBytes;
  if (bytes.length != algorithm.inputLength) {
    return false;
  }
  for (var i = 0; i < signaturePadLength; i++) {
    if (bytes[i] != 0x20) {
      return false;
    }
  }
  final context = role.context;
  for (var i = 0; i < context.length; i++) {
    if (bytes[signaturePadLength + i] != context[i]) {
      return false;
    }
  }
  if (bytes[signaturePadLength + context.length] != 0) {
    return false;
  }
  for (var i = 0; i < hash.length; i++) {
    if (bytes[signaturePadLength + context.length + 1 + i] != hash[i]) {
      return false;
    }
  }
  // Extra capacity is untouched: the model fill is 0xa5
  // outside the framed prefix... checked by the caller.
  return true;
}

void main() {
  group('properties', () {
    test('layout model over hostile lengths and fills', () {
      // (role, algorithm, hash length, output length, fill).
      final gen = Gen.tuple2(
        Gen.tuple3(
          Gen.integer(_b(0), _b(1)),
          Gen.integer(_b(0), _b(1)),
          Gen.integer(_b(0), _b(64)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(160)),
          Gen.integer(_b(0), _b(255)),
        ),
      );
      _check(
        'layout model',
        checkProperty<((BigInt, BigInt, BigInt), (BigInt, BigInt))>(
          _b(15101),
          PbtOptions(numTests: 400, seed: _b(15101)),
          (rng) => gen.sample(rng),
          (t) {
            final role = t.$1.$1.toInt() == 0
                ? CertificateVerifyRole.server
                : CertificateVerifyRole.client;
            final algorithm = t.$1.$2.toInt() == 0
                ? TranscriptHashAlgorithm.sha256
                : TranscriptHashAlgorithm.sha384;
            final hashLength = t.$1.$3.toInt();
            final outputLength = t.$2.$1.toInt();
            final fill = t.$2.$2.toInt();
            final hash = Uint8List.fromList(
              List<int>.generate(hashLength, (i) => (fill + i) & 0xff),
            );
            final output = Uint8List.fromList(
              List<int>.filled(outputLength, 0xa5),
            );
            try {
              final input = buildCertificateVerifyInput(
                role,
                algorithm,
                hash,
                output,
              );
              if (hashLength != algorithm.outputLength ||
                  outputLength < algorithm.inputLength) {
                return false;
              }
              if (input.role != role ||
                  input.transcriptHashAlgorithm != algorithm) {
                return false;
              }
              if (!_layoutHolds(role, algorithm, hash, output, input)) {
                return false;
              }
              for (var i = algorithm.inputLength; i < outputLength; i++) {
                if (output[i] != 0xa5) {
                  return false;
                }
              }
              // Determinism: rebuild and compare by value.
              final again = buildCertificateVerifyInput(
                role,
                algorithm,
                Uint8List.fromList(hash),
                Uint8List.fromList(
                  List<int>.filled(outputLength, 0xa5),
                ),
              );
              return again == input;
            } on InputError catch (error) {
              if (hashLength != algorithm.outputLength) {
                return error == InputError.invalidTranscriptHashLength;
              }
              if (outputLength < algorithm.inputLength) {
                return error == InputError.outputTooShort;
              }
              return false;
            }
          },
        ),
      );
    });
  });
}
