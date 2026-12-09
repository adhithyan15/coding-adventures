/// Edge tests for
/// `coding_adventures_tls13_encrypted_extensions_message`:
/// exact rendering, borrow identity, error passthrough, and
/// the non-copyable value semantics.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_encrypted_extensions_message/tls13_encrypted_extensions_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:test/test.dart';

ExtensionBlockLimits limits(int bytes, int count) =>
    ExtensionBlockLimits(bytes, count);

void main() {
  group('edges', () {
    test('rendering mirrors the reference shape exactly', () {
      final message = decodeEncryptedExtensionsMessage(
        Uint8List.fromList([0, 5, 0, 16, 0, 1, 0xaa]),
        limits(64, 8),
      );
      expect(
        '$message',
        'EncryptedExtensionsMessage { extension_count: 1, '
            'extension_payload_length: 5, body: "[OPAQUE]", .. }',
      );
      final empty = decodeEncryptedExtensionsMessage(
        Uint8List.fromList([0, 0]),
        limits(64, 8),
      );
      expect(
        '$empty',
        'EncryptedExtensionsMessage { extension_count: 0, '
            'extension_payload_length: 0, body: "[OPAQUE]", .. }',
      );
    });

    test('body and entries share one input borrow', () {
      final encoded = Uint8List.fromList([
        0,
        6,
        0,
        16,
        0,
        2,
        0xaa,
        0xbb,
      ]);
      final message = decodeEncryptedExtensionsMessage(
        encoded,
        limits(64, 8),
      );
      expect(identical(message.body, encoded), isTrue);
      // One shared borrow: mutating the body is visible in the entries.
      message.body[6] = 0x5a;
      expect(message.extensions.entries[0].data[0], 0x5a);
      message.extensions.entries[0].data[0] = 0xaa;
      expect(encoded[6], 0xaa);
      expect(identical(message.extensions, message.extensions), isTrue);
    });

    test('parses have identity but no value equality', () {
      EncryptedExtensionsMessage parse() => decodeEncryptedExtensionsMessage(
            Uint8List.fromList([0, 0]),
            limits(64, 8),
          );
      final a = parse();
      final b = parse();
      // The reference value is non-copyable and ordered by
      // parse, not by contents: distinct parses never compare
      // equal.
      expect(a == b, isFalse);
      expect(a == 'not a message', isFalse);
      expect(identical(a, a), isTrue);
    });

    test('every dependency error passes through unwrapped', () {
      // InvalidLimits surfaces from limit construction itself.
      expect(
        () => ExtensionBlockLimits(0, 0),
        throwsA(ExtensionBlockError.invalidLimits),
      );
      // The remaining seven surface from the message decoder.
      final cases = {
        ExtensionBlockError.missingBlockLength: [0],
        ExtensionBlockError.blockLengthMismatch: [0, 1],
        ExtensionBlockError.blockTooLong: [0, 4, 0, 16, 0, 0],
        ExtensionBlockError.truncatedExtensionHeader: [0, 3, 0, 16, 0],
        ExtensionBlockError.truncatedExtensionData: [0, 4, 0, 16, 0, 1],
        ExtensionBlockError.tooManyExtensions: [
          0,
          8,
          0,
          16,
          0,
          0,
          0,
          43,
          0,
          0,
        ],
        ExtensionBlockError.duplicateExtension: [
          0,
          8,
          0,
          16,
          0,
          0,
          0,
          16,
          0,
          0,
        ],
      };
      cases.forEach((error, bytes) {
        final byteLimit = error == ExtensionBlockError.blockTooLong ? 3 : 64;
        final countLimit =
            error == ExtensionBlockError.tooManyExtensions ? 1 : 8;
        try {
          decodeEncryptedExtensionsMessage(
            Uint8List.fromList(bytes),
            limits(byteLimit, countLimit),
          );
          fail('expected $error');
        } on ExtensionBlockError catch (actual) {
          // Same enum, same value: no wrapping.
          expect(identical(actual, error), isTrue);
        }
      });
    });

    test('full capacity messages keep wire order', () {
      final out = <int>[1, 0];
      for (var type = 0; type < 64; type++) {
        out.addAll([(type >> 8) & 0xff, type & 0xff, 0, 0]);
      }
      final message = decodeEncryptedExtensionsMessage(
        Uint8List.fromList(out),
        limits(65535, 64),
      );
      expect(message.extensions.length, 64);
      expect(
        message.extensions.entries[63].extensionType.wireValue,
        63,
      );
      expect(
        message.extensions
            .find(ExtensionType.fromWireValue(7))!
            .extensionType
            .wireValue,
        7,
      );
      expect(
        '$message',
        contains('extension_count: 64'),
      );
    });
  });
}
