/// Edge tests for
/// `coding_adventures_tls13_certificate_request_message`:
/// exact renderings, equality, borrow aliasing, and boundary
/// framing.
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

void main() {
  group('edges', () {
    test('renderings mirror the reference shapes exactly', () {
      expect(maxCertificateRequestContextLength, 255);
      expect(
        '${limits(3, 8, 1)}',
        'CertificateRequestLimits { max_context_length: 3, '
            'extension_limits: ExtensionBlockLimits { max_payload_length: 8, '
            'max_extensions: 1 } }',
      );
      final cases = {
        const CertificateRequestError(InvalidLimits()):
            'TLS 1.3 CertificateRequest error InvalidLimits',
        const CertificateRequestError(MissingContextLength()):
            'TLS 1.3 CertificateRequest error MissingContextLength',
        const CertificateRequestError(ContextTooLong()):
            'TLS 1.3 CertificateRequest error ContextTooLong',
        const CertificateRequestError(TruncatedContext()):
            'TLS 1.3 CertificateRequest error TruncatedContext',
        const CertificateRequestError(EmptyExtensions()):
            'TLS 1.3 CertificateRequest error EmptyExtensions',
        const CertificateRequestError(
          Extensions(ExtensionBlockError.duplicateExtension),
        ): 'TLS 1.3 CertificateRequest error '
            'Extensions(DuplicateExtension)',
      };
      cases.forEach((error, message) => expect('$error', message));

      final request = decodeCertificateRequest(
        Uint8List.fromList([1, 0xaa, 0, 4, 0, 1, 0, 0]),
        limits(1, 8, 1),
      );
      expect(
        '$request',
        'CertificateRequest { body_length: 8, context_length: 1, '
            'context: "[OPAQUE]", extensions: ExtensionBlock { '
            'entry_count: 1, payload_length: 4, entry_data: "[OPAQUE]", .. } }',
      );
    });

    test('limits and kinds compare by value', () {
      expect(limits(3, 8, 1), limits(3, 8, 1));
      expect(limits(3, 8, 1).hashCode, limits(3, 8, 1).hashCode);
      expect(limits(3, 8, 1) == 'not limits', isFalse);
      expect(limits(3, 8, 1) == limits(4, 8, 1), isFalse);
      expect(limits(3, 8, 1) == limits(3, 9, 1), isFalse);
      expect(limits(3, 8, 1) == limits(3, 8, 2), isFalse);

      final kinds = [
        const InvalidLimits(),
        const MissingContextLength(),
        const ContextTooLong(),
        const TruncatedContext(),
        const EmptyExtensions(),
        const Extensions(ExtensionBlockError.missingBlockLength),
      ];
      for (var i = 0; i < kinds.length; i++) {
        expect(kinds[i], kinds[i]);
        expect(kinds[i].hashCode, kinds[i].hashCode);
        for (var j = 0; j < kinds.length; j++) {
          if (i != j) {
            expect(kinds[i] == kinds[j], isFalse);
          }
        }
      }
      expect(
        const Extensions(ExtensionBlockError.missingBlockLength),
        const Extensions(ExtensionBlockError.missingBlockLength),
      );
      expect(
        const Extensions(ExtensionBlockError.missingBlockLength) ==
            const Extensions(ExtensionBlockError.blockLengthMismatch),
        isFalse,
      );
      expect(const InvalidLimits() == 'not a kind', isFalse);

      const error = CertificateRequestError(EmptyExtensions());
      expect(error, const CertificateRequestError(EmptyExtensions()));
      expect(
        error.hashCode,
        const CertificateRequestError(EmptyExtensions()).hashCode,
      );
      expect(
        error == const CertificateRequestError(TruncatedContext()),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
    });

    test('negative ceilings join the invalid channel', () {
      for (final make in [
        () => CertificateRequestLimits(-1, ExtensionBlockLimits(8, 1)),
        () => CertificateRequestLimits(-(1 << 40), ExtensionBlockLimits(8, 1)),
      ]) {
        try {
          make();
          fail('expected invalid limits');
        } on CertificateRequestError catch (error) {
          expect(error.kind, const InvalidLimits());
        }
      }
      expect(limits(0, 8, 1).maxContextLength, 0);
      expect(limits(255, 8, 1).maxContextLength, 255);
    });

    test('borrows alias the input both ways', () {
      final input = Uint8List.fromList([1, 0xaa, 0, 5, 0, 1, 0, 1, 0xbb]);
      final request = decodeCertificateRequest(input, limits(1, 8, 1));
      expect(identical(request.encodedBody, input), isTrue);
      request.context[0] = 0x5a;
      expect(input[1], 0x5a);
      input[1] = 0xaa;
      expect(request.context[0], 0xaa);
      request.extensions.entries[0].data[0] = 0x5c;
      expect(input[8], 0x5c);
    });

    test('values have identity but the request has no equality', () {
      CertificateRequest parse() => decodeCertificateRequest(
            Uint8List.fromList([0, 0, 4, 0, 1, 0, 0]),
            limits(0, 8, 1),
          );
      final a = parse();
      final b = parse();
      expect(a == b, isFalse);
      expect(a == 'not a request', isFalse);
      expect(identical(a, a), isTrue);
    });

    test('every dependency error wraps with its category', () {
      final wrapped = {
        ExtensionBlockError.invalidLimits: 'InvalidLimits',
        ExtensionBlockError.missingBlockLength: 'MissingBlockLength',
        ExtensionBlockError.blockLengthMismatch: 'BlockLengthMismatch',
        ExtensionBlockError.blockTooLong: 'BlockTooLong',
        ExtensionBlockError.truncatedExtensionHeader:
            'TruncatedExtensionHeader',
        ExtensionBlockError.truncatedExtensionData: 'TruncatedExtensionData',
        ExtensionBlockError.tooManyExtensions: 'TooManyExtensions',
        ExtensionBlockError.duplicateExtension: 'DuplicateExtension',
      };
      wrapped.forEach((dep, debug) {
        expect(
          '${CertificateRequestError(Extensions(dep))}',
          'TLS 1.3 CertificateRequest error Extensions($debug)',
        );
      });
    });

    test('maximum context validates at the wire width', () {
      final context = Uint8List.fromList(List.filled(255, 0x42));
      final input = Uint8List.fromList(
        [255, ...context, 0, 4, 0, 1, 0, 0],
      );
      final request = decodeCertificateRequest(input, limits(255, 8, 1));
      expect(request.context.length, 255);
      expect(request.encodedBody.length, 1 + 255 + 6);
      try {
        decodeCertificateRequest(input, limits(254, 8, 1));
        fail('expected context too long');
      } on CertificateRequestError catch (error) {
        expect(error.kind, const ContextTooLong());
      }
    });

    test('declared length past the input truncates', () {
      // Declared 3, only 2 context bytes, nothing after.
      try {
        decodeCertificateRequest(
          Uint8List.fromList([3, 0xaa, 0xbb]),
          limits(3, 8, 1),
        );
        fail('expected truncation');
      } on CertificateRequestError catch (error) {
        expect(error.kind, const TruncatedContext());
      }
      // Declared 255 with an empty tail.
      try {
        decodeCertificateRequest(Uint8List.fromList([255]), limits(255, 8, 1));
        fail('expected truncation');
      } on CertificateRequestError catch (error) {
        expect(error.kind, const TruncatedContext());
      }
    });

    test('context ceiling wins over truncation', () {
      // Declared 5 over a limit of 4 with only 2 bytes present:
      // the ceiling check runs first.
      try {
        decodeCertificateRequest(
          Uint8List.fromList([5, 0xaa, 0xbb]),
          limits(4, 8, 1),
        );
        fail('expected context too long');
      } on CertificateRequestError catch (error) {
        expect(error.kind, const ContextTooLong());
      }
    });
  });
}
