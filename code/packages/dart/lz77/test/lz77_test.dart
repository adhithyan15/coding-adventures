import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_lz77/lz77.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

void _expectTokensEqual(List<Token> actual, List<Token> expected) {
  expect(actual.length).toBe(expected.length);
  for (var i = 0; i < expected.length; i++) {
    expect(actual[i] == expected[i]).toBeTruthy();
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    // =========================================================================
    // Spec vectors
    // =========================================================================
    ..add('spec-vectors/empty-input-produces-no-tokens', (ctx) {
      expect(encode(Uint8List(0))).toHaveLength(0);
      expect(decode(const <Token>[])).toHaveLength(0);
      return const Pass();
    })
    ..add('spec-vectors/no-repetition-emits-literal-tokens', (ctx) {
      final tokens = encode(_enc('ABCDE'));
      expect(tokens).toHaveLength(5);
      for (final current in tokens) {
        expect(current.offset).toBe(0);
        expect(current.length).toBe(0);
      }
      return const Pass();
    })
    ..add('spec-vectors/all-identical-bytes-exploit-overlapping-matches', (
      ctx,
    ) {
      final tokens = encode(_enc('AAAAAAA'));
      expect(tokens).toHaveLength(2);
      expect(tokens[0] == token(0, 0, 65)).toBeTruthy();
      expect(tokens[1].offset).toBe(1);
      expect(tokens[1].length).toBe(5);
      expect(tokens[1].nextChar).toBe(65);
      expect(_dec(decode(tokens))).toBe('AAAAAAA');
      return const Pass();
    })
    ..add('spec-vectors/repeated-pairs-become-backreference', (ctx) {
      final tokens = encode(_enc('ABABABAB'));
      expect(tokens).toHaveLength(3);
      expect(tokens[0] == token(0, 0, 65)).toBeTruthy();
      expect(tokens[1] == token(0, 0, 66)).toBeTruthy();
      expect(tokens[2].offset).toBe(2);
      expect(tokens[2].length).toBe(5);
      expect(tokens[2].nextChar).toBe(66);
      expect(_dec(decode(tokens))).toBe('ABABABAB');
      return const Pass();
    })
    ..add('spec-vectors/aabcbbabc-min-match-3-stays-literal-only', (ctx) {
      final tokens = encode(_enc('AABCBBABC'));
      expect(tokens).toHaveLength(9);
      for (final current in tokens) {
        expect(current.offset).toBe(0);
        expect(current.length).toBe(0);
      }
      expect(_dec(decode(tokens))).toBe('AABCBBABC');
      return const Pass();
    })
    ..add('spec-vectors/aabcbbabc-min-match-2-round-trips', (ctx) {
      final tokens = encode(_enc('AABCBBABC'), 4096, 255, 2);
      expect(_dec(decode(tokens))).toBe('AABCBBABC');
      return const Pass();
    })
    // =========================================================================
    // Round trip
    // =========================================================================
    ..add('round-trip/empty-data', (ctx) {
      expect(decode(encode(Uint8List(0)))).toHaveLength(0);
      return const Pass();
    })
    ..add('round-trip/single-bytes', (ctx) {
      for (final value in <int>[65, 0, 255]) {
        expect(decode(encode(_bytes(value)))).toEqual(_bytes(value));
      }
      return const Pass();
    });

  for (final sample in <String>[
    'hello world',
    'the quick brown fox',
    'ababababab',
    'aaaaaaaaaa',
  ]) {
    final slug = sample.replaceAll(' ', '-');
    suite.add('round-trip/string-$slug', (ctx) {
      expect(_dec(decode(encode(_enc(sample))))).toBe(sample);
      return const Pass();
    });
  }

  suite
    ..add('round-trip/null-bytes', (ctx) {
      final data = _bytes(0, 0, 0);
      expect(decode(encode(data))).toEqual(data);
      return const Pass();
    })
    ..add('round-trip/0xff-bytes', (ctx) {
      final data = _bytes(255, 255, 255);
      expect(decode(encode(data))).toEqual(data);
      return const Pass();
    })
    ..add('round-trip/all-256-byte-values', (ctx) {
      final data = Uint8List.fromList(
        List<int>.generate(256, (index) => index),
      );
      expect(decode(encode(data))).toEqual(data);
      return const Pass();
    })
    ..add('round-trip/compress-and-decompress', (ctx) {
      for (final sample in <String>[
        '',
        'A',
        'ABCDE',
        'AAAAAAA',
        'ABABABAB',
        'hello world',
      ]) {
        final data = _enc(sample);
        expect(decompress(compress(data))).toEqual(data);
      }
      return const Pass();
    })
    // =========================================================================
    // Parameters
    // =========================================================================
    ..add('parameters/offsets-never-exceed-window-size', (ctx) {
      final data = Uint8List(5002);
      data[0] = 88;
      for (var index = 1; index < 5001; index++) {
        data[index] = 89;
      }
      data[5001] = 88;

      final tokens = encode(data, 100);
      for (final current in tokens) {
        expect(current.offset).toBeLessThanOrEqual(100);
      }
      return const Pass();
    })
    ..add('parameters/lengths-never-exceed-max-match', (ctx) {
      final data = Uint8List.fromList(List<int>.filled(1000, 65));
      final tokens = encode(data, 4096, 50);
      for (final current in tokens) {
        expect(current.length).toBeLessThanOrEqual(50);
      }
      return const Pass();
    })
    ..add('parameters/short-matches-stay-as-literals', (ctx) {
      final tokens = encode(_enc('AABAA'), 4096, 255, 2);
      for (final current in tokens) {
        expect(current.length == 0 || current.length >= 2).toBeTruthy();
      }
      return const Pass();
    })
    // =========================================================================
    // Edge cases
    // =========================================================================
    ..add('edge-cases/single-byte-encodes-as-literal-token', (ctx) {
      final tokens = encode(_enc('X'));
      expect(tokens).toHaveLength(1);
      expect(tokens[0] == token(0, 0, 88)).toBeTruthy();
      return const Pass();
    })
    ..add('edge-cases/exact-window-boundary-matches-decode', (ctx) {
      const window = 10;
      final data = Uint8List.fromList(List<int>.filled(window + 1, 88));
      final tokens = encode(data, window);
      expect(tokens.any((current) => current.offset > 0)).toBeTruthy();
      expect(decode(tokens)).toEqual(data);
      return const Pass();
    })
    ..add('edge-cases/overlapping-matches-copied-byte-by-byte', (ctx) {
      final tokens = <Token>[token(0, 0, 65), token(0, 0, 66), token(2, 5, 90)];
      expect(_dec(decode(tokens))).toBe('ABABABAZ');
      return const Pass();
    })
    ..add('edge-cases/binary-data-with-nulls-round-trips', (ctx) {
      final data = _bytes(0, 0, 0, 255, 255);
      expect(decode(encode(data))).toEqual(data);
      return const Pass();
    })
    ..add('edge-cases/very-long-inputs-round-trip', (ctx) {
      final repeated = _enc(List<String>.filled(100, 'Hello, World! ').join());
      final extra = Uint8List.fromList(List<int>.filled(500, 88));
      final data = Uint8List.fromList(<int>[...repeated, ...extra]);
      expect(decode(encode(data))).toEqual(data);
      return const Pass();
    })
    ..add('edge-cases/long-runs-compress-into-few-tokens', (ctx) {
      final data = Uint8List.fromList(List<int>.filled(10000, 65));
      final tokens = encode(data);
      expect(tokens.length).toBeLessThan(50);
      expect(decode(tokens)).toEqual(data);
      return const Pass();
    })
    ..add('edge-cases/initial-buffer-participates-in-decoding', (ctx) {
      final result = decode(<Token>[token(2, 3, 90)], _bytes(65, 66));
      expect(_dec(result)).toBe('ABABAZ');
      return const Pass();
    })
    ..add('edge-cases/decode-rejects-zero-offset-backreferences', (ctx) {
      _expectThrows<FormatException>(() => decode(<Token>[token(0, 3, 90)]));
      return const Pass();
    })
    ..add('edge-cases/decode-rejects-offsets-beyond-decoded-prefix', (ctx) {
      _expectThrows<FormatException>(
        () => decode(<Token>[token(2, 1, 90)], _bytes(65)),
      );
      return const Pass();
    })
    ..add('edge-cases/decode-rejects-literal-tokens-with-nonzero-offset', (
      ctx,
    ) {
      _expectThrows<FormatException>(() => decode(<Token>[token(1, 0, 90)]));
      return const Pass();
    })
    ..add('edge-cases/decode-rejects-negative-match-lengths', (ctx) {
      _expectThrows<FormatException>(() => decode(<Token>[token(0, -1, 90)]));
      return const Pass();
    })
    ..add('edge-cases/decode-rejects-next-char-outside-byte-range', (ctx) {
      _expectThrows<FormatException>(() => decode(<Token>[token(0, 0, 256)]));
      return const Pass();
    })
    // =========================================================================
    // Serialisation
    // =========================================================================
    ..add('serialisation/size-is-four-plus-four-per-token', (ctx) {
      final tokens = <Token>[token(0, 0, 65), token(2, 5, 66)];
      final serialised = serialiseTokens(tokens);
      expect(serialised.length).toBe(4 + 2 * 4);
      return const Pass();
    })
    ..add('serialisation/serialise-and-deserialise-are-inverses', (ctx) {
      final tokens = <Token>[token(0, 0, 65), token(1, 3, 66), token(2, 5, 67)];
      final serialised = serialiseTokens(tokens);
      _expectTokensEqual(deserialiseTokens(serialised), tokens);
      return const Pass();
    })
    ..add('serialisation/empty-serialised-data-yields-no-tokens', (ctx) {
      expect(deserialiseTokens(Uint8List(0))).toHaveLength(0);
      return const Pass();
    })
    ..add('serialisation/truncated-serialised-data-rejected', (ctx) {
      _expectThrows<FormatException>(
        () => deserialiseTokens(Uint8List.fromList(<int>[0, 0, 0, 1, 0, 2, 3])),
      );
      return const Pass();
    })
    ..add('serialisation/deserialised-backreferences-positive-offset', (ctx) {
      _expectThrows<FormatException>(
        () => deserialiseTokens(
          Uint8List.fromList(<int>[0, 0, 0, 1, 0, 0, 3, 90]),
        ),
      );
      return const Pass();
    })
    ..add('serialisation/compress-and-decompress-all-spec-vectors', (ctx) {
      for (final sample in <String>[
        '',
        'ABCDE',
        'AAAAAAA',
        'ABABABAB',
        'AABCBBABC',
      ]) {
        final data = _enc(sample);
        expect(decompress(compress(data))).toEqual(data);
      }
      return const Pass();
    })
    // =========================================================================
    // Behaviour
    // =========================================================================
    ..add('behaviour/incompressible-data-within-overhead-bound', (ctx) {
      final data = Uint8List.fromList(
        List<int>.generate(256, (index) => index),
      );
      final compressed = compress(data);
      expect(compressed.length).toBeLessThanOrEqual(4 * data.length + 10);
      return const Pass();
    })
    ..add('behaviour/repetitive-data-compresses-to-fewer-bytes', (ctx) {
      final data = _enc(List<String>.filled(100, 'ABC').join());
      final compressed = compress(data);
      expect(compressed.length).toBeLessThan(data.length);
      return const Pass();
    })
    ..add('behaviour/compression-is-deterministic', (ctx) {
      final data = _enc('hello world test');
      expect(compress(data)).toEqual(compress(data));
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}

Uint8List _enc(String value) => Uint8List.fromList(utf8.encode(value));

String _dec(Uint8List bytes) => utf8.decode(bytes);

Uint8List _bytes(
  int first, [
  int? second,
  int? third,
  int? fourth,
  int? fifth,
]) {
  final values = <int>[first];
  if (second != null) {
    values.add(second);
  }
  if (third != null) {
    values.add(third);
  }
  if (fourth != null) {
    values.add(fourth);
  }
  if (fifth != null) {
    values.add(fifth);
  }
  return Uint8List.fromList(values);
}
