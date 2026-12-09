/// Mirror tests for
/// `coding_adventures_tls13_encrypted_extensions_message`:
/// every reference test transcribed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_encrypted_extensions_message/tls13_encrypted_extensions_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:test/test.dart';

ExtensionBlockLimits limits(int bytes, int count) =>
    ExtensionBlockLimits(bytes, count);

void main() {
  group('mirrors', () {
    test('decodes the protocol defined empty body', () {
      final encoded = Uint8List.fromList([0, 0]);
      final message = decodeEncryptedExtensionsMessage(
        encoded,
        limits(64, 8),
      );

      expect(message.body, encoded);
      // The borrow is the caller's buffer, not a copy.
      expect(identical(message.body, encoded), isTrue);
      expect(message.extensions.isEmpty, isTrue);
      expect(message.extensions.length, 0);
      expect(message.extensions.payloadLength, 0);
    });

    test('retains exact body and opaque extensions in wire order', () {
      final encoded = Uint8List.fromList([
        0, 11, // extension-vector payload length
        0, 16, 0, 2, 0xaa, 0xbb, // ALPN type with still-opaque data
        0xff, 0x01, 0, 1, 0xcc, // unknown private-use type
      ]);
      final message = decodeEncryptedExtensionsMessage(
        encoded,
        limits(64, 8),
      );
      final entries = message.extensions.entries;

      expect(message.body, encoded);
      expect(entries.length, 2);
      expect(entries[0].extensionType.wireValue, 16);
      expect(entries[0].data, Uint8List.fromList([0xaa, 0xbb]));
      expect(entries[1].extensionType.wireValue, 0xff01);
      expect(entries[1].data, Uint8List.fromList([0xcc]));
      expect(
        message.extensions.find(ExtensionType.fromWireValue(16))!.data,
        Uint8List.fromList([0xaa, 0xbb]),
      );
    });

    test('preserves structural and resource failure categories', () {
      expect(
        () => decodeEncryptedExtensionsMessage(Uint8List(0), limits(64, 8)),
        throwsA(ExtensionBlockError.missingBlockLength),
      );
      expect(
        () => decodeEncryptedExtensionsMessage(
          Uint8List.fromList([0, 1]),
          limits(64, 8),
        ),
        throwsA(ExtensionBlockError.blockLengthMismatch),
      );
      expect(
        () => decodeEncryptedExtensionsMessage(
          Uint8List.fromList([0, 4, 0, 16, 0, 1]),
          limits(64, 8),
        ),
        throwsA(ExtensionBlockError.truncatedExtensionData),
      );
      expect(
        () => decodeEncryptedExtensionsMessage(
          Uint8List.fromList([0, 8, 0, 16, 0, 0, 0, 16, 0, 0]),
          limits(64, 8),
        ),
        throwsA(ExtensionBlockError.duplicateExtension),
      );
      expect(
        () => decodeEncryptedExtensionsMessage(
          Uint8List.fromList([0, 4, 0, 16, 0, 0]),
          limits(3, 8),
        ),
        throwsA(ExtensionBlockError.blockTooLong),
      );
      expect(
        () => decodeEncryptedExtensionsMessage(
          Uint8List.fromList([0, 8, 0, 16, 0, 0, 0, 43, 0, 0]),
          limits(64, 1),
        ),
        throwsA(ExtensionBlockError.tooManyExtensions),
      );
    });

    test('debug output redacts body and extension data', () {
      final encoded = Uint8List.fromList([0, 5, 0, 16, 0, 1, 0xaa]);
      final message = decodeEncryptedExtensionsMessage(
        encoded,
        limits(64, 8),
      );
      final debug = '$message';

      expect(debug.contains('extension_count: 1'), isTrue);
      expect(debug.contains('extension_payload_length: 5'), isTrue);
      expect(debug.contains('[OPAQUE]'), isTrue);
      expect(debug.contains('170'), isFalse);
      expect(debug.contains('0xaa'), isFalse);
    });
  });
}
