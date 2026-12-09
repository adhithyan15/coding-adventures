/// Edge tests for
/// `coding_adventures_tls13_server_hello_message`: sentinel
/// pins, aliasing, exact renderings, equality, boundaries,
/// and check order.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:test/test.dart';

Tls13ServerHelloLimits _limits(
  int messageBytes,
  int extensionPayloadBytes,
  int extensionCount,
) =>
    Tls13ServerHelloLimits(
      messageBytes,
      extensionPayloadBytes,
      extensionCount,
    );

Uint8List _encodedServerHello(List<int> sessionId, List<int> random) =>
    Uint8List.fromList([
      0x03,
      0x03,
      ...random,
      sessionId.length,
      ...sessionId,
      0x13,
      0x01,
      0,
      0,
      6,
      0,
      43,
      0,
      2,
      0x03,
      0x04,
    ]);

void main() {
  group('edges', () {
    test('sentinel pins against the rfc value', () {
      expect(tls13HelloRetryRequestRandom.length, 32);
      expect(
        tls13HelloRetryRequestRandom.sublist(0, 8),
        [0xcf, 0x21, 0xad, 0x74, 0xe5, 0x9a, 0x61, 0x11],
      );
      expect(
        tls13HelloRetryRequestRandom.sublist(24, 32),
        [0x07, 0x9e, 0x09, 0xe2, 0xc8, 0xa8, 0x33, 0x9c],
      );
      // A first-byte difference already classifies ordinary.
      final almost = List<int>.of(tls13HelloRetryRequestRandom);
      almost[0] ^= 0x80;
      final decoded = decodeTls13ServerHello(
        _encodedServerHello([], almost),
        _limits(128, 64, 4),
      );
      expect(decoded.kind, Tls13ServerHelloKind.serverHello);
    });

    test('borrowed bytes alias the decoded input', () {
      final encoded =
          _encodedServerHello([0xaa, 0xbb], List<int>.filled(32, 0x5a));
      final decoded = decodeTls13ServerHello(encoded, _limits(128, 64, 4));
      encoded[2] = 0x00;
      expect(decoded.random[0], 0x00);
      encoded[35] = 0x00;
      expect(decoded.sessionIdEcho[0], 0x00);
      encoded[10] = 0xcc;
      expect(decoded.encoded[10], 0xcc);
    });

    test('diagnostics render exactly', () {
      final decoded = decodeTls13ServerHello(
        _encodedServerHello([0xaa, 0xbb], List<int>.filled(32, 0x5a)),
        _limits(128, 64, 4),
      );
      expect(
        '$decoded',
        'Tls13ServerHello { encoded_length: 48, random: "[OPAQUE]", '
            'kind: ServerHello, session_id_echo_length: 2, '
            'session_id_echo: "[OPAQUE]", cipher_suite: CipherSuiteId(4865), '
            'extensions: ExtensionBlock { entry_count: 1, payload_length: 6, '
            'entry_data: "[OPAQUE]", .. } }',
      );
      expect(
        '${_limits(128, 64, 4)}',
        'Tls13ServerHelloLimits { max_message_length: 128, '
            'extension_limits: ExtensionBlockLimits { '
            'max_payload_length: 64, max_extensions: 4 } }',
      );
      // Full error renderings from a live failure.
      try {
        Tls13ServerHelloLimits(45, 6, 1);
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(
          error.debugName,
          'Tls13ServerHelloError { kind: InvalidLimits, offset: 0 }',
        );
        expect(
          '$error',
          'TLS 1.3 ServerHello error InvalidLimits at byte 0',
        );
      }
      final truncated = Uint8List.fromList(
        _encodedServerHello([], List<int>.filled(32, 0)).sublist(0, 2),
      );
      try {
        decodeTls13ServerHello(truncated, _limits(128, 64, 4));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(
          error.debugName,
          'Tls13ServerHelloError { kind: Truncated(Random), offset: 2 }',
        );
        expect(
          '$error',
          'TLS 1.3 ServerHello error Truncated(Random) at byte 2',
        );
      }
    });

    test('kind and field names cover every variant', () {
      final kinds = <Tls13ServerHelloErrorKind, String>{
        InvalidLimits(): 'InvalidLimits',
        MessageTooLong(): 'MessageTooLong',
        InvalidLegacyVersion(): 'InvalidLegacyVersion',
        SessionIdEchoTooLong(): 'SessionIdEchoTooLong',
        InvalidLegacyCompressionMethod(): 'InvalidLegacyCompressionMethod',
        ExtensionsTooShort(): 'ExtensionsTooShort',
      };
      kinds.forEach((kind, name) {
        expect(kind.debugName, name);
      });
      for (final field in Tls13ServerHelloField.values) {
        expect(
          Truncated(field).debugName,
          'Truncated(${field.debugName})',
        );
      }
      const fields = <Tls13ServerHelloField, String>{
        Tls13ServerHelloField.legacyVersion: 'LegacyVersion',
        Tls13ServerHelloField.random: 'Random',
        Tls13ServerHelloField.sessionIdEchoLength: 'SessionIdEchoLength',
        Tls13ServerHelloField.sessionIdEcho: 'SessionIdEcho',
        Tls13ServerHelloField.cipherSuite: 'CipherSuite',
        Tls13ServerHelloField.legacyCompressionMethod:
            'LegacyCompressionMethod',
      };
      fields.forEach((field, name) {
        expect(field.debugName, name);
      });
      const causes = <ExtensionBlockError, String>{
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
          InvalidExtensions(cause).debugName,
          'InvalidExtensions($name)',
        );
      });
      expect(
        Tls13ServerHelloKind.serverHello.debugName,
        'ServerHello',
      );
      expect(
        Tls13ServerHelloKind.helloRetryRequest.debugName,
        'HelloRetryRequest',
      );
    });

    test('kinds errors limits and suite ids compare by value', () {
      expect(const InvalidLimits(), const InvalidLimits());
      expect(
        const InvalidLimits().hashCode,
        const InvalidLimits().hashCode,
      );
      expect(
        const InvalidLimits() == const MessageTooLong(),
        isFalse,
      );
      expect(const InvalidLimits() == 'nope', isFalse);
      expect(
        const Truncated(Tls13ServerHelloField.random),
        const Truncated(Tls13ServerHelloField.random),
      );
      expect(
        const Truncated(Tls13ServerHelloField.random).hashCode ==
            const Truncated(Tls13ServerHelloField.random).hashCode,
        isTrue,
      );
      expect(
        const Truncated(Tls13ServerHelloField.random) ==
            const Truncated(Tls13ServerHelloField.cipherSuite),
        isFalse,
      );
      expect(
        const InvalidExtensions(ExtensionBlockError.blockTooLong),
        const InvalidExtensions(ExtensionBlockError.blockTooLong),
      );
      expect(
        const InvalidExtensions(ExtensionBlockError.blockTooLong).hashCode,
        const InvalidExtensions(ExtensionBlockError.blockTooLong).hashCode,
      );
      expect(
        const InvalidExtensions(ExtensionBlockError.blockTooLong) ==
            const InvalidExtensions(
              ExtensionBlockError.blockLengthMismatch,
            ),
        isFalse,
      );

      // Errors from identical decodes compare equal.
      Tls13ServerHelloError run() {
        try {
          decodeTls13ServerHello(Uint8List(0), _limits(128, 64, 4));
          throw StateError('unreachable');
        } on Tls13ServerHelloError catch (error) {
          return error;
        }
      }

      expect(run(), run());
      expect(run().hashCode, run().hashCode);
      expect(run() == 'nope', isFalse);

      expect(_limits(128, 64, 4), _limits(128, 64, 4));
      expect(_limits(128, 64, 4).hashCode, _limits(128, 64, 4).hashCode);
      expect(_limits(128, 64, 4) == _limits(127, 64, 4), isFalse);
      expect(_limits(128, 64, 4) == _limits(128, 63, 4), isFalse);
      expect(_limits(128, 64, 4) == _limits(128, 64, 3), isFalse);
      expect(_limits(128, 64, 4) == 'nope', isFalse);

      expect(
        CipherSuiteId.fromWireValue(0x1301),
        CipherSuiteId.fromWireValue(0x1301),
      );
      expect(
        CipherSuiteId.fromWireValue(0x1301).hashCode,
        CipherSuiteId.fromWireValue(0x1301).hashCode,
      );
      expect(
        CipherSuiteId.fromWireValue(0x1301) ==
            CipherSuiteId.fromWireValue(0x1302),
        isFalse,
      );
      expect(CipherSuiteId.fromWireValue(0) == 'nope', isFalse);
    });

    test('suite id boundaries admit u16 only', () {
      expect(CipherSuiteId.fromWireValue(0).wireValue, 0);
      expect(CipherSuiteId.fromWireValue(0xffff).wireValue, 0xffff);
      expect('${CipherSuiteId.fromWireValue(4865)}', 'CipherSuiteId(4865)');
      for (final bad in [-1, 0x10000, 1 << 40]) {
        try {
          CipherSuiteId.fromWireValue(bad);
          fail('expected an error for $bad');
        } on ArgumentError {
          // Expected: unrepresentable as the reference `u16`.
        }
      }
    });

    test('limit boundaries admit the protocol ranges', () {
      final minimum = Tls13ServerHelloLimits(
        tls13ServerHelloMinMessageLength,
        tls13ServerHelloMinExtensionsPayloadLength,
        1,
      );
      expect(
        minimum.maxMessageLength,
        tls13ServerHelloMinMessageLength,
      );
      expect(minimum.maxExtensionsPayloadLength, 6);
      expect(minimum.maxExtensions, 1);
      final maximum = Tls13ServerHelloLimits(
        tls13ServerHelloMaxMessageLength,
        0xffff,
        64,
      );
      expect(maximum.maxMessageLength, tls13ServerHelloMaxMessageLength);
      expect(maximum.maxExtensionsPayloadLength, 0xffff);
      expect(maximum.maxExtensions, 64);

      final bad = [
        (-1, 6, 1),
        (45, 6, 1),
        (65608, 6, 1),
        (1 << 40, 6, 1),
        (128, -1, 1),
        (128, 5, 1),
        (128, 0x10000, 1),
        (128, 6, -1),
        (128, 6, 0),
        (128, 6, 65),
      ];
      for (final (message, payload, count) in bad) {
        try {
          Tls13ServerHelloLimits(message, payload, count);
          fail('expected an error for $message/$payload/$count');
        } on Tls13ServerHelloError catch (error) {
          expect(error.kind, const InvalidLimits());
          expect(error.offset, 0);
        }
      }
    });

    test('check order matches the reference', () {
      // Length beats content: oversized with a bad version
      // still reports MessageTooLong at 0.
      final big = _encodedServerHello([0xaa], List<int>.filled(32, 0));
      big[1] = 0x04;
      try {
        decodeTls13ServerHello(big, _limits(46, 6, 1));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(error.kind, const MessageTooLong());
        expect(error.offset, 0);
      }

      // Version beats random truncation.
      final shortBadVersion = Uint8List.fromList([0x03, 0x04]);
      try {
        decodeTls13ServerHello(shortBadVersion, _limits(128, 64, 4));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(error.kind, const InvalidLegacyVersion());
        expect(error.offset, 0);
      }

      // Session length is policed before session truncation.
      final longShort = Uint8List.fromList(
        _encodedServerHello([], List<int>.filled(32, 0)).sublist(0, 36),
      );
      longShort[34] = 33;
      try {
        decodeTls13ServerHello(longShort, _limits(128, 64, 4));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(error.kind, const SessionIdEchoTooLong());
        expect(error.offset, 34);
      }
    });

    test('extension offsets shift with the session echo', () {
      final encoded =
          _encodedServerHello([0xaa, 0xbb], List<int>.filled(32, 0));
      final missing = Uint8List.fromList(encoded.sublist(0, 40));
      try {
        decodeTls13ServerHello(missing, _limits(128, 64, 4));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(
          error.kind,
          const InvalidExtensions(ExtensionBlockError.missingBlockLength),
        );
        expect(error.offset, 40);
      }

      final short = Uint8List.fromList([
        ...encoded.sublist(0, 40),
        0,
        4,
        0,
        43,
        0,
        0,
      ]);
      try {
        decodeTls13ServerHello(short, _limits(128, 64, 4));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(error.kind, const ExtensionsTooShort());
        expect(error.offset, 40);
      }
    });

    test('empty session echo shifts the cipher suite cut', () {
      final encoded = _encodedServerHello([], List<int>.filled(32, 0));
      final cut = Uint8List.fromList(encoded.sublist(0, 36));
      try {
        decodeTls13ServerHello(cut, _limits(128, 64, 4));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(
          error.kind,
          const Truncated(Tls13ServerHelloField.cipherSuite),
        );
        expect(error.offset, 35);
      }
    });
  });
}
