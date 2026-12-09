/// Mirror tests for
/// `coding_adventures_tls13_extension_block`: every reference
/// test transcribed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:test/test.dart';

ExtensionBlockLimits limits(int bytes, int count) =>
    ExtensionBlockLimits(bytes, count);

void main() {
  group('mirrors', () {
    test('decodes empty known and unknown entries in wire order', () {
      final empty = decodeExtensionBlock(
        Uint8List.fromList([0, 0]),
        limits(64, 8),
      );
      expect(empty.isEmpty, isTrue);
      expect(empty.payloadLength, 0);

      final encoded = Uint8List.fromList([
        0, 11, // complete payload length
        0, 43, 0, 2, 3, 4, // supported_versions syntax, still opaque here
        0xff, 0x01, 0, 1, 0xaa, // unknown private-use type
      ]);
      final block = decodeExtensionBlock(encoded, limits(64, 8));

      expect(block.length, 2);
      expect(block.payloadLength, 11);
      expect(block.entries[0].extensionType.wireValue, 43);
      expect(block.entries[0].data, Uint8List.fromList([3, 4]));
      expect(block.entries[1].extensionType.wireValue, 0xff01);
      expect(block.entries[1].data, Uint8List.fromList([0xaa]));
      expect(
        block.find(ExtensionType.fromWireValue(43))!.data,
        Uint8List.fromList([3, 4]),
      );
      expect(block.find(ExtensionType.fromWireValue(44)), isNull);
    });

    test('rejects length prefix and entry truncation', () {
      expect(
        () => decodeExtensionBlock(Uint8List(0), limits(64, 8)),
        throwsA(ExtensionBlockError.missingBlockLength),
      );
      expect(
        () => decodeExtensionBlock(Uint8List.fromList([0]), limits(64, 8)),
        throwsA(ExtensionBlockError.missingBlockLength),
      );
      expect(
        () => decodeExtensionBlock(
          Uint8List.fromList([0, 1]),
          limits(64, 8),
        ),
        throwsA(ExtensionBlockError.blockLengthMismatch),
      );
      expect(
        () => decodeExtensionBlock(
          Uint8List.fromList([0, 3, 0, 1, 0]),
          limits(64, 8),
        ),
        throwsA(ExtensionBlockError.truncatedExtensionHeader),
      );
      expect(
        () => decodeExtensionBlock(
          Uint8List.fromList([0, 6, 0, 1, 0, 3, 0xaa, 0xbb]),
          limits(64, 8),
        ),
        throwsA(ExtensionBlockError.truncatedExtensionData),
      );
    });

    test('rejects duplicate types and limit exhaustion', () {
      final duplicate = Uint8List.fromList([0, 8, 0, 1, 0, 0, 0, 1, 0, 0]);
      expect(
        () => decodeExtensionBlock(duplicate, limits(64, 8)),
        throwsA(ExtensionBlockError.duplicateExtension),
      );

      final twoEntries = Uint8List.fromList([0, 8, 0, 1, 0, 0, 0, 2, 0, 0]);
      expect(
        () => decodeExtensionBlock(twoEntries, limits(64, 1)),
        throwsA(ExtensionBlockError.tooManyExtensions),
      );
      expect(
        () => decodeExtensionBlock(twoEntries, limits(7, 8)),
        throwsA(ExtensionBlockError.blockTooLong),
      );
    });

    test('accepts the fixed entry capacity without allocation', () {
      final payloadLength = maxExtensions * 4;
      final encoded = <int>[
        (payloadLength >> 8) & 0xff,
        payloadLength & 0xff,
      ];
      for (var value = 0; value < maxExtensions; value++) {
        encoded.addAll([(value >> 8) & 0xff, value & 0xff, 0, 0]);
      }

      final block = decodeExtensionBlock(
        Uint8List.fromList(encoded),
        limits(maxExtensionBlockPayloadLength, maxExtensions),
      );
      expect(block.length, maxExtensions);
      expect(block.entries[63].extensionType.wireValue, 63);
    });

    test('validates caller owned limits', () {
      expect(
        () => ExtensionBlockLimits(maxExtensionBlockPayloadLength + 1, 1),
        throwsA(ExtensionBlockError.invalidLimits),
      );
      expect(
        () => ExtensionBlockLimits(0, 0),
        throwsA(ExtensionBlockError.invalidLimits),
      );
      expect(
        () => ExtensionBlockLimits(0, maxExtensions + 1),
        throwsA(ExtensionBlockError.invalidLimits),
      );
      expect(limits(0, 1).maxPayloadLength, 0);
      expect(limits(0, 1).maxExtensions, 1);
    });

    test('diagnostics are stable and do not expose opaque data', () {
      final encoded = Uint8List.fromList(
        [0, 8, 0, 1, 0, 4, 0xde, 0xad, 0xbe, 0xef],
      );
      final block = decodeExtensionBlock(encoded, limits(8, 1));
      final blockDebug = '$block';
      final entryDebug = '${block.entries[0]}';
      expect(blockDebug.contains('[OPAQUE]'), isTrue);
      expect(entryDebug.contains('[OPAQUE]'), isTrue);
      expect(blockDebug.contains('deadbeef'), isFalse);
      expect(entryDebug.contains('deadbeef'), isFalse);

      final errors = [
        ExtensionBlockError.invalidLimits,
        ExtensionBlockError.missingBlockLength,
        ExtensionBlockError.blockLengthMismatch,
        ExtensionBlockError.blockTooLong,
        ExtensionBlockError.truncatedExtensionHeader,
        ExtensionBlockError.truncatedExtensionData,
        ExtensionBlockError.tooManyExtensions,
        ExtensionBlockError.duplicateExtension,
      ];
      for (final error in errors) {
        expect('$error'.contains('0x'), isFalse);
      }
    });
  });
}
