/// Edge tests for
/// `coding_adventures_tls13_certificate_verify_input`:
/// exact renderings, equality, capacity boundaries, borrow
/// semantics, and check order.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_certificate_verify_input/tls13_certificate_verify_input.dart';
import 'package:test/test.dart';

void main() {
  group('edges', () {
    test('debug rendering is the exact redacted struct', () {
      final sha256Input = buildCertificateVerifyInput(
        CertificateVerifyRole.server,
        TranscriptHashAlgorithm.sha256,
        Uint8List(32),
        Uint8List(maximumInputLength),
      );
      expect(
        '$sha256Input',
        'CertificateVerifyInput { role: Server, '
            'transcript_hash_algorithm: Sha256, .. }',
      );
      final sha384Input = buildCertificateVerifyInput(
        CertificateVerifyRole.client,
        TranscriptHashAlgorithm.sha384,
        Uint8List(48),
        Uint8List(maximumInputLength),
      );
      expect(
        '$sha384Input',
        'CertificateVerifyInput { role: Client, '
            'transcript_hash_algorithm: Sha384, .. }',
      );
      expect(CertificateVerifyRole.server.debugName, 'Server');
      expect(CertificateVerifyRole.client.debugName, 'Client');
      expect(TranscriptHashAlgorithm.sha256.debugName, 'Sha256');
      expect(TranscriptHashAlgorithm.sha384.debugName, 'Sha384');
      expect(
        InputError.invalidTranscriptHashLength.debugName,
        'InvalidTranscriptHashLength',
      );
      expect(InputError.outputTooShort.debugName, 'OutputTooShort');
      expect(CertificateVerifyRole.server.context, serverContext);
      expect(CertificateVerifyRole.client.context, clientContext);
    });

    test('inputs compare by value', () {
      CertificateVerifyInput build(List<int> hash, int fill) =>
          buildCertificateVerifyInput(
            CertificateVerifyRole.server,
            TranscriptHashAlgorithm.sha256,
            Uint8List.fromList(hash),
            Uint8List.fromList(List<int>.filled(maximumInputLength, fill)),
          );
      final hashA = List<int>.filled(32, 0x01);
      final inputA = build(hashA, 0xa5);
      final inputB = build(List<int>.from(hashA), 0xa5);
      expect(inputA, inputB);
      expect(inputA.hashCode, inputB.hashCode);
      expect(inputA, inputA);
      final hashC = List<int>.filled(32, 0x02);
      expect(inputA == build(hashC, 0xa5), isFalse);
      final otherRole = buildCertificateVerifyInput(
        CertificateVerifyRole.client,
        TranscriptHashAlgorithm.sha256,
        Uint8List.fromList(hashA),
        Uint8List(maximumInputLength),
      );
      expect(inputA == otherRole, isFalse);
      final otherAlgorithm = buildCertificateVerifyInput(
        CertificateVerifyRole.server,
        TranscriptHashAlgorithm.sha384,
        Uint8List(48),
        Uint8List(maximumInputLength),
      );
      expect(inputA == otherAlgorithm, isFalse);
      expect(inputA == 'not an input', isFalse);
    });

    test('exact capacity outputs work', () {
      for (final algorithm in TranscriptHashAlgorithm.values) {
        final input = buildCertificateVerifyInput(
          CertificateVerifyRole.server,
          algorithm,
          Uint8List(algorithm.outputLength),
          Uint8List(algorithm.inputLength),
        );
        expect(input.asBytes.length, algorithm.inputLength);
      }
    });

    test('bytes alias output but copy the hash', () {
      final hash = Uint8List.fromList(List<int>.filled(32, 0x01));
      final output = Uint8List(maximumInputLength);
      final input = buildCertificateVerifyInput(
        CertificateVerifyRole.server,
        TranscriptHashAlgorithm.sha256,
        hash,
        output,
      );
      // The hash is copied in: later hash mutation is invisible.
      hash.fillRange(0, hash.length, 0x02);
      expect(input.asBytes.sublist(98), List<int>.filled(32, 0x01));
      // The view aliases the output: later output mutation shows.
      output[0] = 0x00;
      expect(input.asBytes[0], 0x00);
    });

    test('hash length is checked before output capacity', () {
      try {
        buildCertificateVerifyInput(
          CertificateVerifyRole.server,
          TranscriptHashAlgorithm.sha256,
          Uint8List(31),
          Uint8List(0),
        );
        fail('expected an error');
      } on InputError catch (error) {
        expect(error, InputError.invalidTranscriptHashLength);
      }
    });
  });
}
