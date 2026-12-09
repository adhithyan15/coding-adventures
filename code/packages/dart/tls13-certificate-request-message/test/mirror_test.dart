/// Mirror tests for
/// `coding_adventures_tls13_certificate_request_message`:
/// every reference test transcribed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_certificate_request_message/tls13_certificate_request_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:test/test.dart';

CertificateRequestLimits limits(int context, int payload, int count) =>
    CertificateRequestLimits(
      context,
      ExtensionBlockLimits(payload, count),
    );

CertificateRequestErrorKind kindOf(Uint8List input, int c, int p, int n) {
  try {
    decodeCertificateRequest(input, limits(c, p, n));
  } on CertificateRequestError catch (error) {
    return error.kind;
  }
  fail('expected a request error');
}

void main() {
  group('mirrors', () {
    test('decodes empty main handshake context and borrowed extensions', () {
      final encoded = Uint8List.fromList([0, 0, 8, 0, 13, 0, 4, 0, 2, 4, 3]);
      final request = decodeCertificateRequest(encoded, limits(0, 16, 2));

      expect(request.encodedBody, encoded);
      expect(request.context.isEmpty, isTrue);
      expect(request.extensions.length, 1);
      final signatureAlgorithms =
          request.extensions.find(ExtensionType.fromWireValue(13))!;
      expect(
        signatureAlgorithms.data,
        Uint8List.fromList([0, 2, 4, 3]),
      );
    });

    test('retains nonempty context and unknown extension as structural data',
        () {
      final encoded = Uint8List.fromList(
        [3, 0xaa, 0xbb, 0xcc, 0, 5, 0xff, 1, 0, 1, 0x99],
      );
      final request = decodeCertificateRequest(encoded, limits(3, 8, 1));

      expect(request.context, Uint8List.fromList([0xaa, 0xbb, 0xcc]));
      expect(
        request.extensions.entries[0].data,
        Uint8List.fromList([0x99]),
      );
      expect('$request'.contains('context_length: 3'), isTrue);
      expect('$request'.contains('170'), isFalse);
    });

    test('validates context limits before exposing bytes', () {
      try {
        CertificateRequestLimits(
          256,
          ExtensionBlockLimits(8, 1),
        );
        fail('expected invalid limits');
      } on CertificateRequestError catch (error) {
        expect(error.kind, const InvalidLimits());
      }

      final error = kindOf(
        Uint8List.fromList([1, 0xaa, 0, 0]),
        0,
        8,
        1,
      );
      expect(error, const ContextTooLong());
    });

    test('rejects missing and truncated context framing', () {
      expect(
        kindOf(Uint8List(0), 0, 8, 1),
        const MissingContextLength(),
      );
      expect(
        kindOf(Uint8List.fromList([2, 0xaa]), 2, 8, 1),
        const TruncatedContext(),
      );
    });

    test('delegates exact remaining bytes to extension block decoder', () {
      final missing = kindOf(Uint8List.fromList([0, 0]), 0, 8, 1);
      expect(
        missing,
        const Extensions(ExtensionBlockError.missingBlockLength),
      );

      final trailing = kindOf(
        Uint8List.fromList([0, 0, 0, 0]),
        0,
        8,
        1,
      );
      expect(
        trailing,
        const Extensions(ExtensionBlockError.blockLengthMismatch),
      );
    });

    test('rejects structurally empty extension vector', () {
      final input = Uint8List.fromList([0, 0, 0]);
      try {
        decodeCertificateRequest(input, limits(0, 8, 1));
        fail('expected empty extensions');
      } on CertificateRequestError catch (error) {
        expect(error.kind, const EmptyExtensions());
        expect(
          '$error',
          'TLS 1.3 CertificateRequest error EmptyExtensions',
        );
      }
    });

    test('diagnostics retain no context or extension payload', () {
      final input = Uint8List.fromList([1, 0xde, 0]);
      try {
        decodeCertificateRequest(input, limits(1, 8, 1));
        fail('expected an extension failure');
      } on CertificateRequestError catch (error) {
        expect(
          '$error',
          'TLS 1.3 CertificateRequest error Extensions(MissingBlockLength)',
        );
        // The struct `{:?}` spelling has no Dart channel (Dart
        // errors render once); the differential driver
        // transcribes `CertificateRequestError { kind: ... }`
        // instead (category-only, never "222").
      }
    });
  });
}
