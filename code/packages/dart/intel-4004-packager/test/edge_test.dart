/// Edge tests for `coding_adventures_intel4004_packager`:
/// exact encodings, every error message, segment merging,
/// whitespace handling, and origin boundaries.
library;

import 'dart:typed_data';

import 'package:coding_adventures_intel4004_packager/intel4004_packager.dart';
import 'package:test/test.dart';

// The exact Unicode White_Space set, for the wrap probe.
const List<int> _whiteSpace = [
  0x09,
  0x0a,
  0x0b,
  0x0c,
  0x0d,
  0x20,
  0x85,
  0xa0,
  0x1680,
  0x2000,
  0x2001,
  0x2002,
  0x2003,
  0x2004,
  0x2005,
  0x2006,
  0x2007,
  0x2008,
  0x2009,
  0x200a,
  0x2028,
  0x2029,
  0x202f,
  0x205f,
  0x3000,
];

void main() {
  group('edges', () {
    test('encodes exact record bytes', () {
      expect(
        encodeHex(Uint8List.fromList([0xd5, 0xb2, 0x01]), 0),
        ':03000000D5B20175\n:00000001FF\n',
      );
      // One full 16-byte record plus a one-byte tail.
      final bytes = Uint8List.fromList(List.generate(17, (i) => i));
      expect(
        encodeHex(bytes, 0x10),
        ':10001000000102030405060708090A0B0C0D0E0F68\n'
        ':0100200010CF\n'
        ':00000001FF\n',
      );
      // Exactly 16 bytes: a single full record.
      expect(
        encodeHex(Uint8List.fromList(List.generate(16, (i) => i)), 0),
        ':10000000000102030405060708090A0B0C0D0E0F78\n'
        ':00000001FF\n',
      );
      // Wide origins: the field never truncates, while the
      // checksum covers only the low 16 address bits.
      expect(
        encodeHex(Uint8List.fromList([0xaa]), 0x12345),
        ':011234500AAED\n:00000001FF\n',
      );
    });

    test('rejects empty binaries and bad origins', () {
      expect(
        () => encodeHex(Uint8List(0), 0),
        throwsA(
          const Intel4004HexError('binary must be non-empty'),
        ),
      );
      for (final origin in [-1, -(1 << 40)]) {
        expect(
          () => encodeHex(Uint8List.fromList([1]), origin),
          throwsA(isA<ArgumentError>()),
        );
      }
      // The final record address would wrap a 64-bit int.
      expect(
        () => encodeHex(
          Uint8List.fromList(List.filled(17, 0)),
          9223372036854775807,
        ),
        throwsA(isA<ArgumentError>()),
      );
      // One byte at the max int64: address 0x7FFF...F fits.
      final maxed = encodeHex(
        Uint8List.fromList([0]),
        9223372036854775807,
      );
      expect(maxed.startsWith(':017FFFFFFFFFFFFFFF00'), isTrue);
    });

    test('reports every failure with its line number', () {
      final cases = {
        'foo': 'line 1: expected \':\'',
        ':0100000000FF\nfoo': 'line 2: expected \':\'',
        ':zz': 'line 1: invalid hex',
        ':ABC': 'line 1: invalid hex',
        ':0000': 'line 1: record too short',
        ':01000000FF': 'line 1: truncated record',
        ':0100000000FE': 'line 1: checksum mismatch',
        ':0100000300FC': 'line 1: unsupported record type',
        ':000000FF01': 'line 1: unsupported record type',
        // The EOF checksum is validated before the break.
        ':00000001FE': 'line 1: checksum mismatch',
      };
      cases.forEach((text, message) {
        expect(
          () => decodeHex(text),
          throwsA(Intel4004HexError(message)),
        );
      });
    });

    test('skips blanks accepts crlf and stops at eof', () {
      final decoded = decodeHex(
        ':0100000000FF\r\n'
        '\n'
        '   \n'
        ':00000001FF\n'
        'garbage after EOF is ignored\n'
        ':zz also ignored\n',
      );
      expect(decoded.origin, 0);
      expect(decoded.binary, Uint8List.fromList([0]));
      // Blank lines still count for numbering.
      expect(
        () => decodeHex('  \nfoo'),
        throwsA(const Intel4004HexError('line 2: expected \':\'')),
      );
    });

    test('decodes without eof and empty inputs to empty images', () {
      final noEof = decodeHex(':0100000000FF');
      expect(noEof.origin, 0);
      expect(noEof.binary, Uint8List.fromList([0]));
      for (final text in ['', '\n', '   \n\t\n', ':00000001FF\n']) {
        final decoded = decodeHex(text);
        expect(decoded.origin, 0);
        expect(decoded.binary, Uint8List(0));
      }
    });

    test('ignores trailing bytes past the checksum', () {
      final decoded = decodeHex(':0100000000FFAABBCC');
      expect(decoded.origin, 0);
      expect(decoded.binary, Uint8List.fromList([0]));
    });

    test('merges overlapping gapped and unordered segments', () {
      // Later duplicate address wins. Record @0 [AA]:
      // fields 01,00,00,00,AA = 171 -> checksum 256-171 = 85.
      final dup = decodeHex(
        ':0100000000FF\n'
        ':01000000AA55\n',
      );
      expect(dup.binary, Uint8List.fromList([0xaa]));
      // Gap fill: @0 [AA], @4 [BB].
      final gapped = decodeHex(
        ':0100000000FF\n'
        ':01000400BB40\n',
      );
      expect(gapped.origin, 0);
      expect(
        gapped.binary,
        Uint8List.fromList([0, 0, 0, 0, 0xbb]),
      );
      // Overlap: @0 [AA BB CC DD], @2 [11 22] wins the tail.
      // @0: fields 04,00,00,00,AA,BB,CC,DD = 4+170+187+204+221
      //   = 786 -> 786 % 256 = 18 -> checksum 238 = EE.
      // @2: fields 02,00,02,00,11,22 = 2+0+2+0+17+34 = 55
      //   -> checksum 201 = C9.
      final overlapped = decodeHex(
        ':04000000AABBCCDDEE\n'
        ':020002001122C9\n',
      );
      expect(
        overlapped.binary,
        Uint8List.fromList([0xaa, 0xbb, 0x11, 0x22]),
      );
      // Unsorted input still sorts by address.
      final unordered = decodeHex(
        ':01000400BB40\n'
        ':0100000000FF\n',
      );
      expect(unordered.origin, 0);
      expect(
        unordered.binary,
        Uint8List.fromList([0, 0, 0, 0, 0xbb]),
      );
    });

    test('accepts zero length data records', () {
      final atZero = decodeHex(':0000000000');
      expect(atZero.origin, 0);
      expect(atZero.binary, Uint8List(0));
      final atHigh = decodeHex(':00010000FF');
      expect(atHigh.origin, 0x100);
      expect(atHigh.binary, Uint8List(0));
    });

    test('trims exactly the unicode whitespace set', () {
      const record = ':0100000000FF';
      for (final rune in _whiteSpace) {
        final pad = String.fromCharCode(rune);
        final decoded = decodeHex('$pad$record$pad');
        expect(
          decoded.binary,
          Uint8List.fromList([0]),
          reason: 'U+${rune.toRadixString(16)}',
        );
        // Whitespace-only lines are skipped with numbering
        // intact (U+000A itself splits a line, shifting foo to 3).
        final number = rune == 0x0a ? 3 : 2;
        expect(
          () => decodeHex('$pad\nfoo'),
          throwsA(
            Intel4004HexError('line $number: expected \':\''),
          ),
          reason: 'U+${rune.toRadixString(16)}',
        );
      }
      // Lookalikes outside the set are significant.
      for (final rune in [0xfeff, 0x200b, 0x00a0 + 0x3400]) {
        final pad = String.fromCharCode(rune);
        expect(
          () => decodeHex('$pad$record'),
          throwsA(
            const Intel4004HexError('line 1: expected \':\''),
          ),
          reason: 'U+${rune.toRadixString(16)}',
        );
      }
    });

    test('lone surrogates behave as other characters', () {
      expect(
        () => decodeHex('\ud800'),
        throwsA(const Intel4004HexError('line 1: expected \':\'')),
      );
      expect(
        () => decodeHex(':\ud8000'),
        throwsA(const Intel4004HexError('line 1: invalid hex')),
      );
    });

    test('accepts lowercase hex', () {
      final decoded = decodeHex(':0100000000ff');
      expect(decoded.binary, Uint8List.fromList([0]));
    });

    test('values compare and render exactly', () {
      final decoded = decodeHex(':03000000D5B20175\n:00000001FF\n');
      expect(
        '$decoded',
        'DecodedHex { origin: 0, binary: [213, 178, 1] }',
      );
      expect(
        decoded,
        DecodedHex(
          origin: 0,
          binary: Uint8List.fromList([0xd5, 0xb2, 0x01]),
        ),
      );
      expect(
        decoded.hashCode,
        DecodedHex(
          origin: 0,
          binary: Uint8List.fromList([0xd5, 0xb2, 0x01]),
        ).hashCode,
      );
      expect(
        decoded ==
            DecodedHex(
              origin: 1,
              binary: Uint8List.fromList([0xd5, 0xb2, 0x01]),
            ),
        isFalse,
      );
      expect(
        decoded ==
            DecodedHex(
              origin: 0,
              binary: Uint8List.fromList([0xd5, 0xb2]),
            ),
        isFalse,
      );
      expect(
        decoded ==
            DecodedHex(
              origin: 0,
              binary: Uint8List.fromList([0xd5, 0xb2, 0x02]),
            ),
        isFalse,
      );
      expect(decoded == 'not decoded', isFalse);

      const error = Intel4004HexError('line 1: invalid hex');
      expect(error, const Intel4004HexError('line 1: invalid hex'));
      expect(
        error.hashCode,
        const Intel4004HexError('line 1: invalid hex').hashCode,
      );
      expect(
        error == const Intel4004HexError('line 2: invalid hex'),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
      expect('$error', 'line 1: invalid hex');
    });
  });
}
