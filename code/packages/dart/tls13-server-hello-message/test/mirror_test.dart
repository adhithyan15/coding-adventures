/// Behavioral mirrors of the Rust `tls13_server_hello_message`
/// test suite: each `test` below matches one `#[test]` in
/// `tests/tls13_server_hello_message.rs`.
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
  group('mirrors', () {
    test('decodes exact borrowed fields and extensions', () {
      final random = List<int>.filled(32, 0x5a);
      final encoded = _encodedServerHello([0xaa, 0xbb], random);
      final decoded = decodeTls13ServerHello(encoded, _limits(128, 64, 4));

      expect(identical(decoded.encoded, encoded), isTrue);
      expect(decoded.random, random);
      expect(decoded.kind, Tls13ServerHelloKind.serverHello);
      expect(decoded.sessionIdEcho, [0xaa, 0xbb]);
      expect(decoded.cipherSuite.wireValue, 0x1301);
      expect(decoded.extensions.length, 1);
      expect(
        decoded.extensions.entries[0].extensionType.wireValue,
        43,
      );
      expect(decoded.extensions.entries[0].data, [0x03, 0x04]);
    });

    test('classifies only the exact hello retry request random', () {
      final retry = _encodedServerHello([], tls13HelloRetryRequestRandom);
      final decodedRetry = decodeTls13ServerHello(retry, _limits(128, 64, 4));
      expect(decodedRetry.kind, Tls13ServerHelloKind.helloRetryRequest);

      final oneBitDifferent = List<int>.of(tls13HelloRetryRequestRandom);
      oneBitDifferent[31] ^= 1;
      final ordinary = _encodedServerHello([], oneBitDifferent);
      final decodedOrdinary =
          decodeTls13ServerHello(ordinary, _limits(128, 64, 4));
      expect(decodedOrdinary.kind, Tls13ServerHelloKind.serverHello);
    });

    test('accepts zero and maximum session id echo boundaries', () {
      final empty = _encodedServerHello([], List<int>.filled(32, 0));
      decodeTls13ServerHello(
        empty,
        _limits(tls13ServerHelloMinMessageLength, 6, 1),
      );

      final sessionId = List<int>.filled(
        tls13ServerHelloMaxSessionIdEchoLength,
        0x44,
      );
      final maximum = _encodedServerHello(sessionId, List<int>.filled(32, 1));
      final decoded = decodeTls13ServerHello(
        maximum,
        _limits(maximum.length, 6, 1),
      );
      expect(decoded.sessionIdEcho, sessionId);
    });

    test('rejects fixed legacy field violations and long session id', () {
      final wrongVersion = _encodedServerHello([], List<int>.filled(32, 0));
      wrongVersion[1] = 0x04;
      try {
        decodeTls13ServerHello(wrongVersion, _limits(128, 64, 4));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(error.kind, const InvalidLegacyVersion());
        expect(error.offset, 0);
      }

      final longSession = _encodedServerHello([], List<int>.filled(32, 0));
      longSession[34] = 33;
      try {
        decodeTls13ServerHello(longSession, _limits(128, 64, 4));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(error.kind, const SessionIdEchoTooLong());
        expect(error.offset, 34);
      }

      final compression = _encodedServerHello([], List<int>.filled(32, 0));
      compression[37] = 1;
      try {
        decodeTls13ServerHello(compression, _limits(128, 64, 4));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(error.kind, const InvalidLegacyCompressionMethod());
        expect(error.offset, 37);
      }
    });

    test('reports truncated fixed fields at local offsets', () {
      final encoded =
          _encodedServerHello([0xaa, 0xbb], List<int>.filled(32, 0));
      final cases = [
        (0, Tls13ServerHelloField.legacyVersion, 0),
        (2, Tls13ServerHelloField.random, 2),
        (34, Tls13ServerHelloField.sessionIdEchoLength, 34),
        (36, Tls13ServerHelloField.sessionIdEcho, 35),
        (37, Tls13ServerHelloField.cipherSuite, 37),
        (39, Tls13ServerHelloField.legacyCompressionMethod, 39),
      ];
      for (final (length, field, offset) in cases) {
        final prefix = Uint8List.fromList(encoded.sublist(0, length));
        try {
          decodeTls13ServerHello(prefix, _limits(128, 64, 4));
          fail('expected an error for length $length');
        } on Tls13ServerHelloError catch (error) {
          expect(error.kind, Truncated(field));
          expect(error.offset, offset);
        }
      }
    });

    test('delegates exact extension framing and duplicate rejection', () {
      final missingLength = Uint8List.fromList(
        _encodedServerHello([], List<int>.filled(32, 0)).sublist(0, 38),
      );
      try {
        decodeTls13ServerHello(missingLength, _limits(128, 64, 4));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(
          error.kind,
          const InvalidExtensions(ExtensionBlockError.missingBlockLength),
        );
        expect(error.offset, 38);
      }

      final trailing = Uint8List.fromList([
        ..._encodedServerHello([], List<int>.filled(32, 0)),
        0xff,
      ]);
      try {
        decodeTls13ServerHello(trailing, _limits(128, 64, 4));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(
          error.kind,
          const InvalidExtensions(ExtensionBlockError.blockLengthMismatch),
        );
      }

      final prefix =
          _encodedServerHello([], List<int>.filled(32, 0)).sublist(0, 38);
      final duplicate = Uint8List.fromList([
        ...prefix,
        0,
        12,
        0,
        43,
        0,
        2,
        3,
        4,
        0,
        43,
        0,
        2,
        3,
        4,
      ]);
      try {
        decodeTls13ServerHello(duplicate, _limits(128, 64, 4));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(
          error.kind,
          const InvalidExtensions(ExtensionBlockError.duplicateExtension),
        );
      }
    });

    test('enforces message extension and count limits', () {
      try {
        Tls13ServerHelloLimits(
          tls13ServerHelloMinMessageLength - 1,
          6,
          1,
        );
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(error.kind, const InvalidLimits());
      }
      try {
        Tls13ServerHelloLimits(
          tls13ServerHelloMaxMessageLength + 1,
          6,
          1,
        );
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(error.kind, const InvalidLimits());
      }
      try {
        Tls13ServerHelloLimits(128, 5, 1);
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(error.kind, const InvalidLimits());
      }
      try {
        Tls13ServerHelloLimits(128, 6, 0);
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(error.kind, const InvalidLimits());
      }

      final encoded = _encodedServerHello([0xaa], List<int>.filled(32, 0));
      try {
        decodeTls13ServerHello(
          encoded,
          _limits(tls13ServerHelloMinMessageLength, 6, 1),
        );
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(error.kind, const MessageTooLong());
      }

      final prefix =
          _encodedServerHello([], List<int>.filled(32, 0)).sublist(0, 38);
      final shortExtensions = Uint8List.fromList([
        ...prefix,
        0,
        4,
        0,
        43,
        0,
        0,
      ]);
      try {
        decodeTls13ServerHello(shortExtensions, _limits(128, 64, 4));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(error.kind, const ExtensionsTooShort());
      }
    });

    test('debug output redacts random session and extension bytes', () {
      final random = 'RANDOM-BYTES-MUST-STAY-OPAQUE!!!'.codeUnits;
      final encoded = _encodedServerHello('SESSION-SECRET'.codeUnits, random);
      final decoded = decodeTls13ServerHello(encoded, _limits(128, 64, 4));
      final debug = '$decoded';

      expect(debug.contains('[OPAQUE]'), isTrue);
      expect(debug.contains('RANDOM-BYTES'), isFalse);
      expect(debug.contains('SESSION-SECRET'), isFalse);
      expect(debug.contains('0304'), isFalse);

      final prefix = Uint8List.fromList(encoded.sublist(0, 2));
      try {
        decodeTls13ServerHello(prefix, _limits(128, 64, 4));
        fail('expected an error');
      } on Tls13ServerHelloError catch (error) {
        expect(error.debugName.contains('RANDOM-BYTES'), isFalse);
        expect('$error'.contains('SESSION-SECRET'), isFalse);
      }
    });
  });
}
