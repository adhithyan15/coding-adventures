/// Behavioral mirrors of the Rust
/// `tls13_certificate_verify_input` suite: each `test` below
/// matches one `#[test]` in the crate's `src/lib.rs` (plus
/// the crate doctest), with a source-hygiene guard proving
/// the port performs no hashing or signing.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_tls13_certificate_verify_input/tls13_certificate_verify_input.dart';
import 'package:test/test.dart';

void main() {
  group('mirrors', () {
    test('crate doctest frames the server sha256 input', () {
      final transcriptHash = Uint8List.fromList(List<int>.filled(32, 0x42));
      final output = Uint8List(maximumInputLength);
      final input = buildCertificateVerifyInput(
        CertificateVerifyRole.server,
        TranscriptHashAlgorithm.sha256,
        transcriptHash,
        output,
      );
      expect(input.asBytes.length, 130);
    });

    test('server sha256 matches rfc layout', () {
      final transcriptHash = Uint8List.fromList(List<int>.filled(32, 0x01));
      final output = Uint8List.fromList(
        List<int>.filled(maximumInputLength, 0xa5),
      );

      final input = buildCertificateVerifyInput(
        CertificateVerifyRole.server,
        TranscriptHashAlgorithm.sha256,
        transcriptHash,
        output,
      );

      expect(input.role, CertificateVerifyRole.server);
      expect(
        input.transcriptHashAlgorithm,
        TranscriptHashAlgorithm.sha256,
      );
      expect(input.asBytes.length, sha256InputLength);
      expect(
        input.asBytes.sublist(0, 64),
        List<int>.filled(64, 0x20),
      );
      expect(input.asBytes.sublist(64, 97), serverContext);
      expect(input.asBytes[97], 0);
      expect(input.asBytes.sublist(98), transcriptHash);
    });

    test('client sha384 uses client context and exact prefix', () {
      final transcriptHash = Uint8List.fromList(List<int>.filled(48, 0x7b));
      final output = Uint8List.fromList(
        List<int>.filled(maximumInputLength + 3, 0xa5),
      );

      final input = buildCertificateVerifyInput(
        CertificateVerifyRole.client,
        TranscriptHashAlgorithm.sha384,
        transcriptHash,
        output,
      );

      expect(input.role, CertificateVerifyRole.client);
      expect(input.asBytes.length, sha384InputLength);
      expect(input.asBytes.sublist(64, 97), clientContext);
      expect(input.asBytes[97], 0);
      expect(input.asBytes.sublist(98), transcriptHash);
      expect(
        output.sublist(maximumInputLength),
        List<int>.filled(3, 0xa5),
      );
    });

    test('transcript hash lengths fail without mutating output', () {
      final cases = [
        (TranscriptHashAlgorithm.sha256, [31, 33]),
        (TranscriptHashAlgorithm.sha384, [47, 49]),
      ];
      for (final (algorithm, invalidLengths) in cases) {
        for (final invalidLength in invalidLengths) {
          final transcriptHash = Uint8List.fromList(
            List<int>.filled(49, 0x42),
          );
          final output = Uint8List.fromList(
            List<int>.filled(maximumInputLength, 0xa5),
          );

          try {
            buildCertificateVerifyInput(
              CertificateVerifyRole.server,
              algorithm,
              Uint8List.sublistView(transcriptHash, 0, invalidLength),
              output,
            );
            fail('expected an error');
          } on InputError catch (error) {
            expect(
              error,
              InputError.invalidTranscriptHashLength,
            );
          }
          expect(output, List<int>.filled(maximumInputLength, 0xa5));
        }
      }
    });

    test('short output fails without mutating output', () {
      for (final algorithm in TranscriptHashAlgorithm.values) {
        final transcriptHash = Uint8List.fromList(
          List<int>.filled(48, 0x42),
        );
        final output = Uint8List.fromList(
          List<int>.filled(maximumInputLength - 1, 0xa5),
        );
        final outputLength = algorithm.inputLength - 1;

        try {
          buildCertificateVerifyInput(
            CertificateVerifyRole.client,
            algorithm,
            Uint8List.sublistView(
              transcriptHash,
              0,
              algorithm.outputLength,
            ),
            Uint8List.sublistView(output, 0, outputLength),
          );
          fail('expected an error');
        } on InputError catch (error) {
          expect(error, InputError.outputTooShort);
        }
        expect(output, List<int>.filled(maximumInputLength - 1, 0xa5));
      }
    });

    test('public lengths and contexts are exact', () {
      expect(serverContext.length, 33);
      expect(clientContext.length, 33);
      expect(TranscriptHashAlgorithm.sha256.outputLength, 32);
      expect(TranscriptHashAlgorithm.sha384.outputLength, 48);
      expect(TranscriptHashAlgorithm.sha256.inputLength, 130);
      expect(TranscriptHashAlgorithm.sha384.inputLength, 146);
      expect(sha256InputLength, 130);
      expect(sha384InputLength, 146);
      expect(maximumInputLength, 146);
    });

    test('debug output omits input bytes', () {
      final transcriptHash = Uint8List.fromList(List<int>.filled(32, 0x7b));
      final output = Uint8List(maximumInputLength);
      final input = buildCertificateVerifyInput(
        CertificateVerifyRole.server,
        TranscriptHashAlgorithm.sha256,
        transcriptHash,
        output,
      );

      final debug = '$input';
      expect(debug.contains('Server'), isTrue);
      expect(debug.contains('Sha256'), isTrue);
      expect(debug.contains('123'), isFalse);
      expect(debug.contains('bytes'), isFalse);
    });

    test('errors are stable and redacted', () {
      expect(
        '${InputError.invalidTranscriptHashLength}',
        'invalid transcript hash length',
      );
      expect(
        '${InputError.outputTooShort}',
        'output buffer is too short',
      );
    });

    test('source performs no hashing or signing', () {
      final source = File(
        'lib/src/tls13_certificate_verify_input.dart',
      ).readAsStringSync();
      expect(source.contains('buildCertificateVerifyInput'), isTrue);
      for (final forbidden in [
        'sha256(',
        'sha384(',
        ' sign(',
        'Signature',
        'digest(',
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
