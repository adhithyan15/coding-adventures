import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_lzw/lzw.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    // =========================================================================
    // Constants
    // =========================================================================
    ..add('constants/match-cmp03-specification', (ctx) {
      expect(clearCode).toBe(256);
      expect(stopCode).toBe(257);
      expect(initialNextCode).toBe(258);
      expect(initialCodeSize).toBe(9);
      expect(maxCodeSize).toBe(16);
      return const Pass();
    })
    // =========================================================================
    // BitWriter and BitReader
    // =========================================================================
    ..add('bit-writer-reader/empty-writer-flushes-to-empty-byte-list', (ctx) {
      final writer = BitWriter();
      writer.flush();
      expect(writer.bytes()).toHaveLength(0);
      return const Pass();
    })
    ..add('bit-writer-reader/round-trips-single-9-bit-code', (ctx) {
      final writer = BitWriter()
        ..write(clearCode, 9)
        ..flush();
      final reader = BitReader(writer.bytes());
      expect(reader.read(9)).toBe(clearCode);
      return const Pass();
    })
    ..add('bit-writer-reader/round-trips-multiple-9-bit-codes', (ctx) {
      const codes = <int>[clearCode, 65, 66, 258, stopCode];
      final writer = BitWriter();
      for (final code in codes) {
        writer.write(code, 9);
      }
      writer.flush();

      final reader = BitReader(writer.bytes());
      for (final code in codes) {
        expect(reader.read(9)).toBe(code);
      }
      return const Pass();
    })
    ..add('bit-writer-reader/reader-rejects-exhausted-streams', (ctx) {
      final reader = BitReader(Uint8List(0));
      _expectThrows<FormatException>(() => reader.read(9));
      return const Pass();
    })
    ..add('bit-writer-reader/writer-rejects-codes-exceeding-width', (ctx) {
      final writer = BitWriter();
      _expectThrows<RangeError>(() => writer.write(512, 9));
      return const Pass();
    })
    ..add('bit-writer-reader/writer-rejects-non-positive-widths', (ctx) {
      final writer = BitWriter();
      _expectThrows<RangeError>(() => writer.write(1, 0));
      return const Pass();
    })
    ..add('bit-writer-reader/reader-rejects-non-positive-widths', (ctx) {
      final reader = BitReader(Uint8List.fromList(<int>[0]));
      _expectThrows<RangeError>(() => reader.read(0));
      return const Pass();
    })
    // =========================================================================
    // encodeCodes
    // =========================================================================
    ..add('encode-codes/empty-input-becomes-clear-then-stop', (ctx) {
      expect(encodeCodes(Uint8List(0))).toEqual(<int>[clearCode, stopCode]);
      return const Pass();
    })
    ..add('encode-codes/single-byte-becomes-clear-65-stop', (ctx) {
      expect(encodeCodes(_enc('A'))).toEqual(<int>[clearCode, 65, stopCode]);
      return const Pass();
    })
    ..add('encode-codes/two-distinct-bytes-become-clear-65-66-stop', (ctx) {
      expect(encodeCodes(_enc('AB')))
          .toEqual(<int>[clearCode, 65, 66, stopCode]);
      return const Pass();
    })
    ..add('encode-codes/ababab-matches-spec-trace', (ctx) {
      expect(encodeCodes(_enc('ABABAB'))).toEqual(<int>[
        clearCode,
        65,
        66,
        258,
        258,
        stopCode,
      ]);
      return const Pass();
    })
    ..add('encode-codes/aaaaaaa-matches-tricky-token-trace', (ctx) {
      expect(encodeCodes(_enc('AAAAAAA'))).toEqual(<int>[
        clearCode,
        65,
        258,
        259,
        65,
        stopCode,
      ]);
      return const Pass();
    })
    // =========================================================================
    // decodeCodes
    // =========================================================================
    ..add('decode-codes/clear-stop-decodes-to-empty', (ctx) {
      expect(decodeCodes(const <int>[clearCode, stopCode])).toHaveLength(0);
      return const Pass();
    })
    ..add('decode-codes/clear-65-stop-decodes-to-a', (ctx) {
      expect(decodeCodes(const <int>[clearCode, 65, stopCode]))
          .toEqual(_enc('A'));
      return const Pass();
    })
    ..add('decode-codes/clear-65-66-258-258-stop-decodes-to-ababab', (ctx) {
      expect(
        decodeCodes(const <int>[clearCode, 65, 66, 258, 258, stopCode]),
      ).toEqual(_enc('ABABAB'));
      return const Pass();
    })
    ..add('decode-codes/tricky-token-stream-decodes-to-aaaaaaa', (ctx) {
      expect(
        decodeCodes(const <int>[clearCode, 65, 258, 259, 65, stopCode]),
      ).toEqual(_enc('AAAAAAA'));
      return const Pass();
    })
    ..add('decode-codes/clear-mid-stream-resets-dictionary', (ctx) {
      expect(
        decodeCodes(const <int>[clearCode, 65, clearCode, 66, stopCode]),
      ).toEqual(_enc('AB'));
      return const Pass();
    })
    ..add('decode-codes/requires-clear-code-at-start', (ctx) {
      _expectThrows<FormatException>(
        () => decodeCodes(const <int>[65, stopCode]),
      );
      return const Pass();
    })
    ..add('decode-codes/requires-stop-code-at-end', (ctx) {
      _expectThrows<FormatException>(
        () => decodeCodes(const <int>[clearCode, 65]),
      );
      return const Pass();
    })
    ..add('decode-codes/rejects-codes-after-stop-code', (ctx) {
      _expectThrows<FormatException>(
        () => decodeCodes(const <int>[clearCode, 65, stopCode, 66]),
      );
      return const Pass();
    })
    ..add('decode-codes/rejects-invalid-codes-beyond-next-slot', (ctx) {
      _expectThrows<FormatException>(
        () => decodeCodes(const <int>[clearCode, 9999, stopCode]),
      );
      return const Pass();
    })
    ..add('decode-codes/rejects-negative-codes', (ctx) {
      _expectThrows<FormatException>(
        () => decodeCodes(const <int>[clearCode, -1, stopCode]),
      );
      return const Pass();
    })
    ..add('decode-codes/rejects-tricky-tokens-without-previous-code', (ctx) {
      _expectThrows<FormatException>(
        () => decodeCodes(const <int>[clearCode, 258, stopCode]),
      );
      return const Pass();
    })
    ..add('decode-codes/rejects-negative-declared-lengths', (ctx) {
      _expectThrows<RangeError>(
        () => decodeCodes(const <int>[clearCode, stopCode], -2),
      );
      return const Pass();
    })
    ..add('decode-codes/rejects-outputs-exceeding-declared-length', (ctx) {
      _expectThrows<FormatException>(
        () => decodeCodes(const <int>[clearCode, 65, stopCode], 0),
      );
      return const Pass();
    })
    ..add('decode-codes/rejects-outputs-short-of-declared-length', (ctx) {
      _expectThrows<FormatException>(
        () => decodeCodes(const <int>[clearCode, 65, stopCode], 2),
      );
      return const Pass();
    })
    // =========================================================================
    // packCodes and unpackCodes
    // =========================================================================
    ..add('pack-unpack-codes/store-original-length-in-header', (ctx) {
      final packed = packCodes(const <int>[clearCode, stopCode], 42);
      final view = ByteData.sublistView(packed);
      expect(view.getUint32(0, Endian.big)).toBe(42);
      return const Pass();
    })
    ..add('pack-unpack-codes/round-trip-ababab-codes', (ctx) {
      const codes = <int>[clearCode, 65, 66, 258, 258, stopCode];
      final unpacked = unpackCodes(packCodes(codes, 6));
      expect(unpacked.originalLength).toBe(6);
      expect(unpacked.codes).toEqual(codes);
      return const Pass();
    })
    ..add('pack-unpack-codes/round-trip-aaaaaaa-codes', (ctx) {
      const codes = <int>[clearCode, 65, 258, 259, 65, stopCode];
      final unpacked = unpackCodes(packCodes(codes, 7));
      expect(unpacked.originalLength).toBe(7);
      expect(unpacked.codes).toEqual(codes);
      return const Pass();
    })
    ..add('pack-unpack-codes/empty-input-packs-to-7-bytes', (ctx) {
      expect(compress(Uint8List(0)).length).toBe(7);
      return const Pass();
    })
    ..add('pack-unpack-codes/rejects-incomplete-headers', (ctx) {
      _expectThrows<FormatException>(
        () => unpackCodes(Uint8List.fromList(<int>[0, 0, 0])),
      );
      return const Pass();
    })
    ..add('pack-unpack-codes/rejects-empty-payloads-after-header', (ctx) {
      _expectThrows<FormatException>(
        () => unpackCodes(Uint8List.fromList(<int>[0, 0, 0, 0])),
      );
      return const Pass();
    })
    ..add('pack-unpack-codes/rejects-missing-clear-code-at-start', (ctx) {
      final writer = BitWriter()
        ..write(65, 9)
        ..flush();
      final bytes = Uint8List(4 + writer.bytes().length)
        ..setAll(4, writer.bytes());
      _expectThrows<FormatException>(() => unpackCodes(bytes));
      return const Pass();
    })
    ..add('pack-unpack-codes/rejects-streams-ending-before-stop-code', (ctx) {
      final writer = BitWriter()
        ..write(clearCode, 9)
        ..write(65, 9)
        ..flush();
      final bytes = Uint8List(4 + writer.bytes().length)
        ..setAll(4, writer.bytes());
      _expectThrows<FormatException>(() => unpackCodes(bytes));
      return const Pass();
    })
    ..add('pack-unpack-codes/rejects-non-zero-padding-bits-after-stop-code', (
      ctx,
    ) {
      final packed = packCodes(const <int>[clearCode, stopCode], 0);
      packed[packed.length - 1] |= 0x04;
      _expectThrows<FormatException>(() => unpackCodes(packed));
      return const Pass();
    })
    ..add('pack-unpack-codes/rejects-trailing-bytes-after-stop-code', (ctx) {
      final packed = packCodes(const <int>[clearCode, stopCode], 0);
      final tampered = Uint8List.fromList(<int>[...packed, 0]);
      _expectThrows<FormatException>(() => unpackCodes(tampered));
      return const Pass();
    })
    ..add('pack-unpack-codes/rejects-non-positive-decompression-limits', (
      ctx,
    ) {
      _expectThrows<RangeError>(
        () => unpackCodes(packCodes(const <int>[clearCode, stopCode], 0), 0),
      );
      _expectThrows<RangeError>(
        () => decompress(packCodes(const <int>[clearCode, stopCode], 0), 0),
      );
      return const Pass();
    })
    ..add('pack-unpack-codes/rejects-declared-output-lengths-above-cap', (
      ctx,
    ) {
      final packed = packCodes(const <int>[clearCode, stopCode], 5);
      _expectThrows<FormatException>(() => unpackCodes(packed, 4));
      _expectThrows<FormatException>(() => decompress(packed, 4));
      return const Pass();
    })
    ..add('pack-unpack-codes/pack-codes-validates-stream-shape-and-widths', (
      ctx,
    ) {
      _expectThrows<FormatException>(
        () => packCodes(const <int>[65, stopCode], 1),
      );
      _expectThrows<FormatException>(
        () => packCodes(const <int>[clearCode, 600, stopCode], 1),
      );
      _expectThrows<FormatException>(
        () => packCodes(const <int>[clearCode, 65], 1),
      );
      _expectThrows<FormatException>(
        () => packCodes(const <int>[clearCode, -1, stopCode], 1),
      );
      _expectThrows<RangeError>(
        () => packCodes(const <int>[clearCode, stopCode], -1),
      );
      return const Pass();
    });

  // ===========================================================================
  // compress and decompress
  // ===========================================================================
  const roundTripSamples = <String>[
    '',
    'A',
    'AB',
    'ABABAB',
    'AAAAAAA',
    'AABABC',
    'hello world',
    'the quick brown fox',
    'ababababab',
    'aaaaaaaaaa',
  ];
  for (var i = 0; i < roundTripSamples.length; i++) {
    final sample = roundTripSamples[i];
    final slug = sample.isEmpty ? 'empty' : sample.replaceAll(' ', '-');
    suite.add('compress-decompress/ascii-$i-$slug', (ctx) {
      expect(_roundTripString(sample)).toBe(sample);
      return const Pass();
    });
  }

  suite
    ..add('compress-decompress/full-byte-range-round-trips', (ctx) {
      final data = Uint8List.fromList(
        List<int>.generate(256, (index) => index),
      );
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    })
    ..add('compress-decompress/all-zeros-round-trip', (ctx) {
      expect(decompress(compress(Uint8List(100)))).toEqual(Uint8List(100));
      return const Pass();
    })
    ..add('compress-decompress/all-0xff-bytes-round-trip', (ctx) {
      final data = Uint8List.fromList(List<int>.filled(100, 0xff));
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    })
    ..add('compress-decompress/binary-repeating-data-round-trips', (ctx) {
      final data = Uint8List.fromList(
        List<int>.generate(512, (index) => index % 256),
      );
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    })
    ..add('compress-decompress/long-repetitive-text-compresses', (ctx) {
      final data = _enc('ABCABC' * 100);
      expect(compress(data).length).toBeLessThan(data.length);
      return const Pass();
    })
    ..add('compress-decompress/all-same-data-compresses', (ctx) {
      final data = Uint8List.fromList(List<int>.filled(10000, 0x42));
      expect(compress(data).length).toBeLessThan(data.length);
      return const Pass();
    })
    ..add('compress-decompress/compress-is-deterministic', (ctx) {
      final data = _enc('hello world test');
      expect(compress(data)).toEqual(compress(data));
      return const Pass();
    })
    ..add('compress-decompress/code-size-growth-past-9-bits-round-trips', (
      ctx,
    ) {
      final data = Uint8List.fromList(
        List<int>.generate(1024, (index) => index % 256),
      );
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}

Uint8List _enc(String value) => Uint8List.fromList(utf8.encode(value));

String _roundTripString(String value) =>
    utf8.decode(decompress(compress(_enc(value))));
