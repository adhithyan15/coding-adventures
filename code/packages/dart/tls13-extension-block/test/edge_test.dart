/// Edge tests for `coding_adventures_tls13_extension_block`:
/// exact renderings, equality, unrepresentable inputs,
/// capacity boundaries, and error precedence.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:test/test.dart';

ExtensionBlockLimits limits(int bytes, int count) =>
    ExtensionBlockLimits(bytes, count);

Uint8List encode(List<(int, List<int>)> entries) {
  final out = <int>[0, 0];
  for (final (type, data) in entries) {
    out.addAll([
      (type >> 8) & 0xff,
      type & 0xff,
      (data.length >> 8) & 0xff,
      data.length & 0xff,
      ...data,
    ]);
  }
  final payload = out.length - 2;
  out[0] = (payload >> 8) & 0xff;
  out[1] = payload & 0xff;
  return Uint8List.fromList(out);
}

void main() {
  group('edges', () {
    test('renderings mirror the reference shapes exactly', () {
      expect('${ExtensionType.fromWireValue(43)}', 'ExtensionType(43)');
      expect('${ExtensionType.fromWireValue(0)}', 'ExtensionType(0)');
      expect(
        '${ExtensionType.fromWireValue(0xffff)}',
        'ExtensionType(65535)',
      );
      final block = decodeExtensionBlock(
        encode([
          (43, [3, 4])
        ]),
        limits(64, 8),
      );
      expect(
        '${block.entries[0]}',
        'Extension { extension_type: ExtensionType(43), data_length: 2, '
            'data: "[OPAQUE]" }',
      );
      expect(
        '$block',
        'ExtensionBlock { entry_count: 1, payload_length: 6, '
            'entry_data: "[OPAQUE]", .. }',
      );
      expect(
        '${limits(64, 8)}',
        'ExtensionBlockLimits { max_payload_length: 64, max_extensions: 8 }',
      );
      final messages = {
        ExtensionBlockError.invalidLimits: 'invalid TLS extension-block limits',
        ExtensionBlockError.missingBlockLength:
            'missing TLS extension-block length',
        ExtensionBlockError.blockLengthMismatch:
            'TLS extension-block length mismatch',
        ExtensionBlockError.blockTooLong:
            'TLS extension block exceeds byte limit',
        ExtensionBlockError.truncatedExtensionHeader:
            'truncated TLS extension header',
        ExtensionBlockError.truncatedExtensionData:
            'truncated TLS extension data',
        ExtensionBlockError.tooManyExtensions:
            'TLS extension block exceeds count limit',
        ExtensionBlockError.duplicateExtension: 'duplicate TLS extension type',
      };
      messages.forEach((error, message) => expect('$error', message));
    });

    test('limits equality and boundaries', () {
      expect(limits(64, 8), limits(64, 8));
      expect(limits(64, 8).hashCode, limits(64, 8).hashCode);
      expect(limits(64, 8) == 'not limits', isFalse);
      expect(limits(64, 8) == limits(63, 8), isFalse);
      expect(limits(64, 8) == limits(64, 7), isFalse);
      // Exact ceilings are valid; one past is not.
      expect(limits(65535, 64).maxPayloadLength, 65535);
      expect(
        () => ExtensionBlockLimits(65536, 64),
        throwsA(ExtensionBlockError.invalidLimits),
      );
      expect(
        () => ExtensionBlockLimits(65535, 65),
        throwsA(ExtensionBlockError.invalidLimits),
      );
      expect(limits(0, 1).maxExtensions, 1);
      // Negatives join the invalid channel.
      for (final make in [
        () => ExtensionBlockLimits(-1, 1),
        () => ExtensionBlockLimits(0, -1),
        () => ExtensionBlockLimits(-1, -1),
      ]) {
        expect(make, throwsA(ExtensionBlockError.invalidLimits));
      }
    });

    test('extension types check the u16 range', () {
      for (final bad in [-1, 65536, 1 << 40, -(1 << 40)]) {
        expect(
          () => ExtensionType.fromWireValue(bad),
          throwsA(isA<ArgumentError>()),
        );
      }
      expect(ExtensionType.fromWireValue(0).wireValue, 0);
      expect(ExtensionType.fromWireValue(0xffff).wireValue, 0xffff);
      expect(
        ExtensionType.fromWireValue(43),
        ExtensionType.fromWireValue(43),
      );
      expect(
        ExtensionType.fromWireValue(43).hashCode,
        ExtensionType.fromWireValue(43).hashCode,
      );
      expect(
        ExtensionType.fromWireValue(43) == ExtensionType.fromWireValue(44),
        isFalse,
      );
      expect(ExtensionType.fromWireValue(43) == 'not a type', isFalse);
    });

    test('entry equality compares type and data bytes', () {
      ExtensionBlock parse(List<(int, List<int>)> entries) =>
          decodeExtensionBlock(encode(entries), limits(65535, 64));
      final a = parse([
        (43, [3, 4])
      ]).entries[0];
      final b = parse([
        (43, [3, 4])
      ]).entries[0];
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a == 'not an entry', isFalse);
      expect(
          a ==
              parse([
                (44, [3, 4])
              ]).entries[0],
          isFalse);
      expect(
          a ==
              parse([
                (43, [3])
              ]).entries[0],
          isFalse);
      expect(
          a ==
              parse([
                (43, [3, 5])
              ]).entries[0],
          isFalse);
    });

    test('trailing and short payloads mismatch', () {
      // Declared 0, one trailing byte.
      expect(
        () => decodeExtensionBlock(
          Uint8List.fromList([0, 0, 0]),
          limits(64, 8),
        ),
        throwsA(ExtensionBlockError.blockLengthMismatch),
      );
      // Declared 5, three present.
      expect(
        () => decodeExtensionBlock(
          Uint8List.fromList([0, 5, 1, 2, 3]),
          limits(64, 8),
        ),
        throwsA(ExtensionBlockError.blockLengthMismatch),
      );
    });

    test('find scans in wire order', () {
      final block = decodeExtensionBlock(
        encode([
          (10, [1]),
          (20, [2]),
          (30, [3])
        ]),
        limits(64, 8),
      );
      for (final (type, byte) in [(10, 1), (20, 2), (30, 3)]) {
        final found = block.find(ExtensionType.fromWireValue(type))!;
        expect(found.data, Uint8List.fromList([byte]));
      }
      expect(block.find(ExtensionType.fromWireValue(11)), isNull);
      final empty = decodeExtensionBlock(
        Uint8List.fromList([0, 0]),
        limits(64, 8),
      );
      expect(empty.find(ExtensionType.fromWireValue(10)), isNull);
    });

    test('borrowed entries are unmodifiable', () {
      final block = decodeExtensionBlock(
        encode([
          (43, [3, 4])
        ]),
        limits(64, 8),
      );
      expect(
        () => block.entries.add(block.entries[0]),
        throwsUnsupportedError,
      );
      expect(block.length, 1);
    });

    test('entry data views alias the input both ways', () {
      final input = encode([
        (43, [3, 4])
      ]);
      final block = decodeExtensionBlock(input, limits(64, 8));
      block.entries[0].data[0] = 0x5a;
      expect(input[6], 0x5a);
      input[6] = 0x03;
      expect(block.entries[0].data[0], 0x03);
    });

    test('empty extension data is valid', () {
      final block = decodeExtensionBlock(
        encode([(0, []), (0xffff, [])]),
        limits(64, 8),
      );
      expect(block.length, 2);
      expect(block.entries[0].data, Uint8List(0));
      expect(block.entries[1].extensionType.wireValue, 0xffff);
    });

    test('sixty fifth entry exceeds the count ceiling', () {
      final entries = [for (var type = 0; type < 65; type++) (type, <int>[])];
      expect(
        () => decodeExtensionBlock(
          encode(entries),
          limits(65535, 64),
        ),
        throwsA(ExtensionBlockError.tooManyExtensions),
      );
      // The same 65 entries fit a wider count ceiling.
      final block = decodeExtensionBlock(
        encode(entries.sublist(0, 64)),
        limits(65535, 64),
      );
      expect(block.length, 64);
    });

    test('duplicates fail anywhere with any data', () {
      // Non-adjacent duplicate with different data.
      final spaced = encode([
        (1, [1]),
        (2, [2]),
        (1, [9, 9])
      ]);
      expect(
        () => decodeExtensionBlock(spaced, limits(64, 8)),
        throwsA(ExtensionBlockError.duplicateExtension),
      );
      // Triple occurrence.
      final triple = encode([(7, []), (7, []), (7, [])]);
      expect(
        () => decodeExtensionBlock(triple, limits(64, 8)),
        throwsA(ExtensionBlockError.duplicateExtension),
      );
    });

    test('full 64 KiB payloads validate at the ceiling', () {
      final big = encode([(1, List.filled(65531, 0x61))]);
      expect(big.length, 65537);
      final block = decodeExtensionBlock(big, limits(65535, 64));
      expect(block.payloadLength, 65535);
      expect(block.entries[0].data.length, 65531);
      expect(
        () => decodeExtensionBlock(big, limits(65534, 64)),
        throwsA(ExtensionBlockError.blockTooLong),
      );
    });

    test('error precedence is count then header then data then dup', () {
      // Count beats a truncated second header.
      final truncatedSecond = Uint8List.fromList([
        0, 6, // payload length
        0, 1, 0, 0, // first entry, complete
        0, 2, // second header cut off
      ]);
      expect(
        () => decodeExtensionBlock(truncatedSecond, limits(64, 1)),
        throwsA(ExtensionBlockError.tooManyExtensions),
      );
      expect(
        () => decodeExtensionBlock(truncatedSecond, limits(64, 8)),
        throwsA(ExtensionBlockError.truncatedExtensionHeader),
      );
      // Data bounds beat duplicate detection.
      final dupTruncated = Uint8List.fromList([
        0, 9, // payload length
        0, 1, 0, 0, // first entry, complete
        0, 1, 0, 5, 0xaa, // duplicate type, data cut off
      ]);
      expect(
        () => decodeExtensionBlock(dupTruncated, limits(64, 8)),
        throwsA(ExtensionBlockError.truncatedExtensionData),
      );
      // Length equality beats the byte ceiling.
      expect(
        () => decodeExtensionBlock(
          Uint8List.fromList([0, 9, 1, 2, 3, 4, 5, 6, 7, 8]),
          limits(7, 8),
        ),
        throwsA(ExtensionBlockError.blockLengthMismatch),
      );
    });
  });
}
