/// Behavioral mirrors of the Rust `tls13_client_hello_message`
/// test suite: each `test` below matches one `#[test]` in
/// `tests/tls13_client_hello_message.rs`.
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
      0x03, 0x03,
      ...List<int>.filled(32, 0x11),
      0, // empty legacy session ID
      0, 4, 0x13, 0x01, 0x7a, 0x7a,
      1, 0, // single null compression method
      0, 8, 0, 43, 0, 4, 0x03, 0x04, 0x03, 0x03,
    ]);

void main() {
  group('mirrors', () {
    test('decodes and retains the exact structural client hello', () {
      final body = _validBody();
      final message = decodeClientHello(body, _limits(8, 64, 8));

      expect(message.body, body);
      expect(identical(message.body, body), isTrue);
      expect(message.random, List<int>.filled(32, 0x11));
      expect(message.legacySessionId, isEmpty);
      expect(message.cipherSuiteCount, 2);
      expect(message.cipherSuite(0), 0x1301);
      expect(message.cipherSuite(1), 0x7a7a);
      expect(message.cipherSuite(2), isNull);
      expect(message.cipherSuites.toList(), [0x1301, 0x7a7a]);
      expect(message.extensions.length, 1);
      expect(message.extensions.payloadLength, 8);
      expect(
        message.extensions.find(ExtensionType.fromWireValue(43))!.data,
        [0x03, 0x04, 0x03, 0x03],
      );
    });

    test('accepts the corrected seven byte extension payload minimum', () {
      final body = _validBody();
      body.setRange(43, 45, [0, 7]);
      body.setRange(47, 49, [0, 3]);
      body.setRange(49, 52, [2, 0x03, 0x04]);
      final truncated = Uint8List.fromList(body.sublist(0, 52));

      final message = decodeClientHello(truncated, _limits(8, 64, 8));
      expect(
        message.extensions.payloadLength,
        minClientHelloExtensionPayloadLength,
      );
      expect(message.extensions.length, 1);
      expect(
        message.extensions.find(ExtensionType.fromWireValue(43))!.data,
        [2, 0x03, 0x04],
      );
    });

    test('accepts the maximum legacy session id length', () {
      final original = _validBody();
      final body = Uint8List.fromList([
        ...original.sublist(0, 34),
        32,
        ...List<int>.filled(32, 0x22),
        ...original.sublist(35),
      ]);

      final message = decodeClientHello(body, _limits(8, 64, 8));
      expect(message.legacySessionId, List<int>.filled(32, 0x22));
    });

    test('rejects fixed field and session id failures', () {
      try {
        decodeClientHello(Uint8List(0), _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.missingFixedFields);
      }

      final badVersion = _validBody();
      badVersion[1] = 0x04;
      try {
        decodeClientHello(badVersion, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.invalidLegacyVersion);
      }

      final tooLong = _validBody();
      tooLong[34] = 33;
      try {
        decodeClientHello(tooLong, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.legacySessionIdTooLong);
      }

      final truncated = Uint8List.fromList(_validBody().sublist(0, 35));
      truncated[34] = 2;
      final grown = Uint8List.fromList([...truncated, 0xaa]);
      try {
        decodeClientHello(grown, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.truncatedLegacySessionId);
      }
    });

    test('rejects cipher suite framing and resource failures', () {
      final missing = Uint8List.fromList(_validBody().sublist(0, 35));
      try {
        decodeClientHello(missing, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.missingCipherSuiteLength);
      }

      final empty = _validBody();
      empty.setRange(35, 37, [0, 0]);
      try {
        decodeClientHello(empty, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.emptyCipherSuiteList);
      }

      final odd = _validBody();
      odd.setRange(35, 37, [0, 3]);
      try {
        decodeClientHello(odd, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.oddCipherSuiteLength);
      }

      try {
        decodeClientHello(_validBody(), _limits(1, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.tooManyCipherSuites);
      }

      final truncated = Uint8List.fromList(_validBody().sublist(0, 39));
      truncated.setRange(35, 37, [0, 4]);
      try {
        decodeClientHello(truncated, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.truncatedCipherSuites);
      }
    });

    test('requires the single null legacy compression method', () {
      final missing = Uint8List.fromList(_validBody().sublist(0, 41));
      try {
        decodeClientHello(missing, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.missingCompressionMethodsLength);
      }

      final truncated = Uint8List.fromList(_validBody().sublist(0, 42));
      truncated[41] = 1;
      try {
        decodeClientHello(truncated, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.truncatedCompressionMethods);
      }

      final nonzero = _validBody();
      nonzero[42] = 1;
      try {
        decodeClientHello(nonzero, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.invalidCompressionMethods);
      }

      final pair = _validBody();
      pair[41] = 2;
      final grown = Uint8List.fromList([
        ...pair.sublist(0, 43),
        0,
        ...pair.sublist(43),
      ]);
      try {
        decodeClientHello(grown, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.invalidCompressionMethods);
      }
    });

    test('preserves extension framing and resource failures', () {
      final missing = Uint8List.fromList(_validBody().sublist(0, 43));
      try {
        decodeClientHello(missing, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(
          error,
          ClientHelloError.extensions(
            ExtensionBlockError.missingBlockLength,
          ),
        );
      }

      final empty = Uint8List.fromList(_validBody().sublist(0, 45));
      empty.setRange(43, 45, [0, 0]);
      try {
        decodeClientHello(empty, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.extensionVectorTooShort);
      }

      try {
        decodeClientHello(_validBody(), _limits(8, 7, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(
          error,
          ClientHelloError.extensions(ExtensionBlockError.blockTooLong),
        );
      }

      final trailing = Uint8List.fromList([..._validBody(), 0]);
      try {
        decodeClientHello(trailing, _limits(8, 64, 8));
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(
          error,
          ClientHelloError.extensions(
            ExtensionBlockError.blockLengthMismatch,
          ),
        );
      }
    });

    test('validates limits and redacts message and iterator diagnostics', () {
      final extensionLimits = ExtensionBlockLimits(64, 8);
      try {
        ClientHelloLimits(0, extensionLimits);
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.invalidCipherSuiteLimit);
      }
      try {
        ClientHelloLimits(maxCipherSuiteCount + 1, extensionLimits);
        fail('expected an error');
      } on ClientHelloError catch (error) {
        expect(error, ClientHelloError.invalidCipherSuiteLimit);
      }
      final maximum = ClientHelloLimits(maxCipherSuiteCount, extensionLimits);
      expect(maximum.maxCipherSuiteCount, maxCipherSuiteCount);
      expect(maximum.extensionLimits, extensionLimits);

      final body = _validBody();
      final message = decodeClientHello(body, _limits(8, 64, 8));
      final debug = '$message';
      expect(debug.contains('cipher_suite_count: 2'), isTrue);
      expect(debug.contains('[OPAQUE]'), isTrue);
      for (final disclosed in ['17', '0x11', '4865', '31354']) {
        expect(debug.contains(disclosed), isFalse);
      }

      final suites = message.cipherSuites;
      final freshDebug = '$suites';
      expect(freshDebug.contains('remaining_suite_count: 2'), isTrue);
      expect(freshDebug.contains('[OPAQUE]'), isTrue);
      expect(freshDebug.contains('19'), isFalse);
      expect(freshDebug.contains('122'), isFalse);
      expect(suites.moveNext(), isTrue);
      expect(suites.current, 0x1301);
      final partialDebug = '$suites';
      expect(partialDebug.contains('remaining_suite_count: 1'), isTrue);
      expect(partialDebug.contains('122'), isFalse);
    });

    test('errors have stable payload free messages', () {
      final cases = <ClientHelloError, String>{
        ClientHelloError.invalidCipherSuiteLimit:
            'invalid ClientHello cipher-suite limit',
        ClientHelloError.missingFixedFields: 'missing ClientHello fixed fields',
        ClientHelloError.invalidLegacyVersion:
            'invalid ClientHello legacy version',
        ClientHelloError.legacySessionIdTooLong:
            'ClientHello legacy session ID is too long',
        ClientHelloError.truncatedLegacySessionId:
            'truncated ClientHello legacy session ID',
        ClientHelloError.missingCipherSuiteLength:
            'missing ClientHello cipher-suite length',
        ClientHelloError.emptyCipherSuiteList:
            'empty ClientHello cipher-suite list',
        ClientHelloError.oddCipherSuiteLength:
            'odd ClientHello cipher-suite length',
        ClientHelloError.tooManyCipherSuites:
            'ClientHello cipher-suite list exceeds caller limit',
        ClientHelloError.truncatedCipherSuites:
            'truncated ClientHello cipher-suite list',
        ClientHelloError.missingCompressionMethodsLength:
            'missing ClientHello compression-method length',
        ClientHelloError.truncatedCompressionMethods:
            'truncated ClientHello compression methods',
        ClientHelloError.invalidCompressionMethods:
            'invalid ClientHello compression methods',
        ClientHelloError.extensionVectorTooShort:
            'ClientHello extension vector is too short',
        ClientHelloError.extensions(ExtensionBlockError.duplicateExtension):
            'invalid ClientHello extension vector',
      };
      cases.forEach((error, message) {
        expect('$error', message);
      });
    });
  });
}
