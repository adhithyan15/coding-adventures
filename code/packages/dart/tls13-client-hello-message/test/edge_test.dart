/// Edge tests for
/// `coding_adventures_tls13_client_hello_message`: aliasing,
/// exact renderings, equality, boundaries, check order, and
/// iterator semantics.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:test/test.dart';

ClientHelloLimits _limits(int suites, int extensionBytes, int extensions) =>
    ClientHelloLimits(
      suites,
      ExtensionBlockLimits(extensionBytes, extensions),
    );

Uint8List _validBody() => Uint8List.fromList([
      0x03,
      0x03,
      ...List<int>.filled(32, 0x11),
      0,
      0,
      4,
      0x13,
      0x01,
      0x7a,
      0x7a,
      1,
      0,
      0,
      8,
      0,
      43,
      0,
      4,
      0x03,
      0x04,
      0x03,
      0x03,
    ]);

void main() {
  group('edges', () {
    test('borrowed bytes alias the decoded input', () {
      final body = _validBody();
      final message = decodeClientHello(body, _limits(8, 64, 8));
      // Mutating the input is misuse, but the views must
      // observe it exactly as the reference borrows would.
      body[2] = 0xaa;
      expect(message.random[0], 0xaa);
      body[37] = 0xaa;
      expect(message.cipherSuite(0), 0xaa01);
      body[10] = 0xbb;
      expect(message.body[10], 0xbb);
    });

    test('session views alias and empty views are zero length', () {
      final original = _validBody();
      final body = Uint8List.fromList([
        ...original.sublist(0, 34),
        4,
        0xde,
        0xad,
        0xbe,
        0xef,
        ...original.sublist(35),
      ]);
      final message = decodeClientHello(body, _limits(8, 64, 8));
      expect(message.legacySessionId, [0xde, 0xad, 0xbe, 0xef]);
      body[36] = 0x00;
      expect(message.legacySessionId[1], 0x00);
      expect(message.legacySessionId.length, 4);

      final empty = decodeClientHello(_validBody(), _limits(8, 64, 8));
      expect(empty.legacySessionId.length, 0);
    });

    test('diagnostics render exactly', () {
      final message = decodeClientHello(_validBody(), _limits(8, 64, 8));
      expect(
        '$message',
        'ClientHelloMessage { body: "[OPAQUE]", random: "[OPAQUE]", '
            'legacy_session_id_length: 0, cipher_suite_count: 2, '
            'extension_count: 1, extension_payload_length: 8, .. }',
      );
      final suites = message.cipherSuites;
      expect(
        '$suites',
        'CipherSuiteIter { remaining_suite_count: 2, '
            'remaining: "[OPAQUE]", .. }',
      );
      expect(suites.moveNext(), isTrue);
      expect(
        '$suites',
        'CipherSuiteIter { remaining_suite_count: 1, '
            'remaining: "[OPAQUE]", .. }',
      );
      expect(
        '${_limits(8, 64, 8)}',
        'ClientHelloLimits { max_cipher_suite_count: 8, '
            'extension_limits: ExtensionBlockLimits { '
            'max_payload_length: 64, max_extensions: 8 } }',
      );
    });

    test('debug names cover every variant and dependency cause', () {
      final units = <ClientHelloError, String>{
        ClientHelloError.invalidCipherSuiteLimit: 'InvalidCipherSuiteLimit',
        ClientHelloError.missingFixedFields: 'MissingFixedFields',
        ClientHelloError.invalidLegacyVersion: 'InvalidLegacyVersion',
        ClientHelloError.legacySessionIdTooLong: 'LegacySessionIdTooLong',
        ClientHelloError.truncatedLegacySessionId: 'TruncatedLegacySessionId',
        ClientHelloError.missingCipherSuiteLength: 'MissingCipherSuiteLength',
        ClientHelloError.emptyCipherSuiteList: 'EmptyCipherSuiteList',
        ClientHelloError.oddCipherSuiteLength: 'OddCipherSuiteLength',
        ClientHelloError.tooManyCipherSuites: 'TooManyCipherSuites',
        ClientHelloError.truncatedCipherSuites: 'TruncatedCipherSuites',
        ClientHelloError.missingCompressionMethodsLength:
            'MissingCompressionMethodsLength',
        ClientHelloError.truncatedCompressionMethods:
            'TruncatedCompressionMethods',
        ClientHelloError.invalidCompressionMethods: 'InvalidCompressionMethods',
        ClientHelloError.extensionVectorTooShort: 'ExtensionVectorTooShort',
      };
      units.forEach((error, name) {
        expect(error.debugName, name);
      });
      final causes = <ExtensionBlockError, String>{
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
      causes.forEach((cause, name) {
        expect(
          ClientHelloError.extensions(cause).debugName,
          'Extensions($name)',
        );
      });
    });

    test('errors and limits compare by value', () {
      expect(
        ClientHelloError.missingFixedFields,
        ClientHelloError.missingFixedFields,
      );
      expect(
        ClientHelloError.missingFixedFields.hashCode,
        ClientHelloError.missingFixedFields.hashCode,
      );
      expect(
        ClientHelloError.missingFixedFields ==
            ClientHelloError.invalidLegacyVersion,
        isFalse,
      );
      expect(ClientHelloError.missingFixedFields == 'nope', isFalse);
      expect(
        ClientHelloError.extensions(ExtensionBlockError.blockTooLong),
        ClientHelloError.extensions(ExtensionBlockError.blockTooLong),
      );
      expect(
        ClientHelloError.extensions(ExtensionBlockError.blockTooLong)
                .hashCode ==
            ClientHelloError.extensions(ExtensionBlockError.blockTooLong)
                .hashCode,
        isTrue,
      );
      expect(
        ClientHelloError.extensions(ExtensionBlockError.blockTooLong) ==
            ClientHelloError.extensions(
              ExtensionBlockError.blockLengthMismatch,
            ),
        isFalse,
      );
      expect(
        ClientHelloError.extensions(ExtensionBlockError.blockTooLong) ==
            ClientHelloError.extensionVectorTooShort,
        isFalse,
      );

      expect(_limits(8, 64, 8), _limits(8, 64, 8));
      expect(_limits(8, 64, 8).hashCode, _limits(8, 64, 8).hashCode);
      expect(_limits(8, 64, 8) == _limits(7, 64, 8), isFalse);
      expect(_limits(8, 64, 8) == _limits(8, 63, 8), isFalse);
      expect(_limits(8, 64, 8) == _limits(8, 64, 7), isFalse);
      expect(_limits(8, 64, 8) == 'nope', isFalse);
    });

    test('limit boundaries admit 1 and 32767, reject the rest', () {
      final ext = ExtensionBlockLimits(64, 8);
      expect(ClientHelloLimits(1, ext).maxCipherSuiteCount, 1);
      expect(
        ClientHelloLimits(maxCipherSuiteCount, ext).maxCipherSuiteCount,
        maxCipherSuiteCount,
      );
      for (final bad in [-1, 0, maxCipherSuiteCount + 1, 1 << 40]) {
        try {
          ClientHelloLimits(bad, ext);
          fail('expected an error for $bad');
        } on ClientHelloError catch (error) {
          expect(error, ClientHelloError.invalidCipherSuiteLimit);
        }
      }
    });

    test('cipher suite indexing rejects out of range', () {
      final message = decodeClientHello(_validBody(), _limits(8, 64, 8));
      expect(message.cipherSuite(-1), isNull);
      expect(message.cipherSuite(2), isNull);
      expect(message.cipherSuite(1 << 60), isNull);
      expect(message.cipherSuite(1), 0x7a7a);
    });

    test('iteration is consuming, fused, and restartable', () {
      final message = decodeClientHello(_validBody(), _limits(8, 64, 8));
      final suites = message.cipherSuites;
      expect(suites.length, 2);
      expect(suites.remainingSuiteCount, 2);
      expect(suites.moveNext(), isTrue);
      expect(suites.current, 0x1301);
      expect(suites.length, 1);
      // The iterable is the iterator: traversal consumes the
      // remainder, exactly as in the reference.
      expect(suites.toList(), [0x7a7a]);
      expect(suites.length, 0);
      expect(suites.moveNext(), isFalse);
      expect(suites.moveNext(), isFalse);
      expect(suites.length, 0);
      // A fresh traversal restarts from the message.
      expect(message.cipherSuites.toList(), [0x1301, 0x7a7a]);
      final collected = [for (final s in message.cipherSuites) s];
      expect(collected, [0x1301, 0x7a7a]);
    });

    test('check order matches the reference', () {
      // Session length is policed before truncation.
      final longShort = Uint8List.fromList(_validBody().sublist(0, 36));
      longShort[34] = 33;
      try {
        decodeClientHello(longShort, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.legacySessionIdTooLong);
      }

      // Suite count is policed before truncation.
      final manyShort = Uint8List.fromList([
        ..._validBody().sublist(0, 35),
        0, 20, // 10 suites declared, none present
      ]);
      try {
        decodeClientHello(manyShort, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.tooManyCipherSuites);
      }

      // Odd length beats the count limit.
      final odd = _validBody();
      odd.setRange(35, 37, [0, 3]);
      try {
        decodeClientHello(odd, _limits(1, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.oddCipherSuiteLength);
      }

      // A count exactly at the limit is accepted.
      decodeClientHello(_validBody(), _limits(2, 64, 8));
    });

    test('empty compression vector is invalid, not truncated', () {
      final body = _validBody();
      body[41] = 0;
      try {
        decodeClientHello(body, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.invalidCompressionMethods);
      }
    });

    test('extensions accessor returns the retained block', () {
      final message = decodeClientHello(_validBody(), _limits(8, 64, 8));
      expect(identical(message.extensions, message.extensions), isTrue);
    });
  });
}
