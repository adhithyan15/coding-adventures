import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_lz78/lz78.dart';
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
    ..add('spec-vectors/empty-input', (ctx) {
      expect(encode(Uint8List(0))).toHaveLength(0);
      expect(decode(const <Token>[], 0)).toHaveLength(0);
      return const Pass();
    })
    ..add('spec-vectors/single-byte', (ctx) {
      final tokens = encode(_enc('A'));
      _expectTokensEqual(tokens, <Token>[token(0, 65)]);
      expect(decode(tokens, 1)).toEqual(_enc('A'));
      return const Pass();
    })
    ..add('spec-vectors/no-repetition-emits-literal-only-tokens', (ctx) {
      final tokens = encode(_enc('ABCDE'));
      expect(tokens).toHaveLength(5);
      for (final current in tokens) {
        expect(current.dictIndex).toBe(0);
      }
      return const Pass();
    })
    ..add('spec-vectors/aabcbbabc-matches-spec-trace', (ctx) {
      final want = <Token>[
        token(0, 65),
        token(1, 66),
        token(0, 67),
        token(0, 66),
        token(4, 65),
        token(4, 67),
      ];
      _expectTokensEqual(encode(_enc('AABCBBABC')), want);
      expect(_roundTripString('AABCBBABC')).toBe('AABCBBABC');
      return const Pass();
    })
    ..add('spec-vectors/ababab-ends-with-flush-token', (ctx) {
      final want = <Token>[
        token(0, 65),
        token(0, 66),
        token(1, 66),
        token(3, 0),
      ];
      _expectTokensEqual(encode(_enc('ABABAB')), want);
      expect(_roundTripString('ABABAB')).toBe('ABABAB');
      return const Pass();
    })
    ..add('spec-vectors/all-identical-bytes-produce-dictionary-growth', (ctx) {
      final tokens = encode(_enc('AAAAAAA'));
      expect(tokens).toHaveLength(4);
      expect(tokens[0] == token(0, 65)).toBeTruthy();
      expect(tokens[1] == token(1, 65)).toBeTruthy();
      expect(tokens[2] == token(2, 65)).toBeTruthy();
      expect(tokens[3] == token(1, 0)).toBeTruthy();
      return const Pass();
    })
    ..add('spec-vectors/repeated-pairs-compress', (ctx) {
      expect(_roundTripString('ABABABAB')).toBe('ABABABAB');
      expect(encode(_enc('ABABABAB')).length).toBeLessThan(8);
      return const Pass();
    });

  // ===========================================================================
  // Round trip
  // ===========================================================================
  const roundTripSamples = <String>[
    '',
    'A',
    'ABCDE',
    'AAAAAAA',
    'ABABABAB',
    'AABCBBABC',
    'hello world',
    'the quick brown fox',
    'ababababab',
    'aaaaaaaaaa',
  ];
  for (var i = 0; i < roundTripSamples.length; i++) {
    final sample = roundTripSamples[i];
    final slug = sample.isEmpty ? 'empty' : sample.replaceAll(' ', '-');
    suite.add('round-trip/ascii-$i-$slug', (ctx) {
      expect(_roundTripString(sample)).toBe(sample);
      return const Pass();
    });
  }

  suite
    ..add('round-trip/binary-zeros', (ctx) {
      final data = Uint8List(3);
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    })
    ..add('round-trip/binary-255s', (ctx) {
      final data = Uint8List.fromList(<int>[255, 255, 255]);
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    })
    ..add('round-trip/full-byte-range', (ctx) {
      final data = Uint8List.fromList(
        List<int>.generate(256, (index) => index),
      );
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    })
    ..add('round-trip/binary-repeat', (ctx) {
      final data = Uint8List.fromList(<int>[0, 1, 2, 0, 1, 2]);
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    })
    ..add('round-trip/binary-null-and-max-mix', (ctx) {
      final data = Uint8List.fromList(<int>[0, 0, 0, 255, 255]);
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    })
    // =========================================================================
    // Parameters
    // =========================================================================
    ..add('parameters/max-dict-size-respected', (ctx) {
      final tokens = encode(_enc('ABCABCABCABCABC'), 10);
      for (final current in tokens) {
        expect(current.dictIndex).toBeLessThan(10);
      }
      return const Pass();
    })
    ..add('parameters/max-dict-size-1-keeps-everything-literal', (ctx) {
      final tokens = encode(_enc('AAAA'), 1);
      for (final current in tokens) {
        expect(current.dictIndex).toBe(0);
      }
      return const Pass();
    })
    // =========================================================================
    // Trie cursor
    // =========================================================================
    ..add('trie-cursor/step-insert-and-reset-mirror-encoder-model', (ctx) {
      final cursor = TrieCursor();
      expect(cursor.atRoot).toBeTruthy();
      expect(cursor.dictId).toBe(0);

      expect(cursor.step(65)).toBeFalsy();
      cursor.insert(65, 1);
      expect(cursor.step(65)).toBeTruthy();
      expect(cursor.dictId).toBe(1);
      expect(cursor.atRoot).toBeFalsy();

      cursor.reset();
      expect(cursor.atRoot).toBeTruthy();
      expect(cursor.dictId).toBe(0);
      return const Pass();
    })
    // =========================================================================
    // Edge cases
    // =========================================================================
    ..add('edge-cases/single-byte-stays-literal', (ctx) {
      _expectTokensEqual(encode(_enc('X')), <Token>[token(0, 88)]);
      return const Pass();
    })
    ..add('edge-cases/two-literals-decode-cleanly', (ctx) {
      final tokens = <Token>[token(0, 65), token(0, 66)];
      expect(decode(tokens)).toEqual(_enc('AB'));
      return const Pass();
    })
    ..add('edge-cases/flush-token-round-trip', (ctx) {
      expect(_roundTripString('ABABAB')).toBe('ABABAB');
      return const Pass();
    })
    ..add('edge-cases/all-null-bytes-round-trip', (ctx) {
      final data = Uint8List(100);
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    })
    ..add('edge-cases/all-max-bytes-round-trip', (ctx) {
      final data = Uint8List.fromList(List<int>.filled(100, 255));
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    })
    ..add('edge-cases/very-long-inputs-round-trip', (ctx) {
      final repeated = _enc(List<String>.filled(100, 'Hello, World! ').join());
      final suffix = Uint8List.fromList(
        List<int>.generate(256, (index) => index),
      );
      final data = Uint8List.fromList(<int>[...repeated, ...suffix]);
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    })
    ..add('edge-cases/decode-rejects-dictionary-indexes-beyond-built-table', (
      ctx,
    ) {
      _expectThrows<FormatException>(() => decode(<Token>[token(1, 65)]));
      return const Pass();
    })
    ..add('edge-cases/decode-rejects-negative-dictionary-indexes', (ctx) {
      _expectThrows<FormatException>(() => decode(<Token>[token(-1, 65)]));
      return const Pass();
    })
    ..add('edge-cases/decode-rejects-next-char-outside-byte-range', (ctx) {
      _expectThrows<FormatException>(() => decode(<Token>[token(0, 256)]));
      return const Pass();
    })
    ..add('edge-cases/decode-rejects-declared-lengths-too-large', (ctx) {
      _expectThrows<FormatException>(() => decode(<Token>[token(0, 65)], 2));
      return const Pass();
    })
    ..add('edge-cases/decode-rejects-declared-lengths-too-small', (ctx) {
      _expectThrows<FormatException>(() => decode(<Token>[token(0, 65)], 0));
      return const Pass();
    })
    ..add('edge-cases/decode-rejects-overflow-from-reconstructed-sequences', (
      ctx,
    ) {
      _expectThrows<FormatException>(
        () => decode(<Token>[token(0, 65), token(1, 0)], 1),
      );
      return const Pass();
    })
    // =========================================================================
    // Serialisation
    // =========================================================================
    ..add('serialisation/wire-format-eight-bytes-plus-four-per-token', (ctx) {
      final compressed = compress(_enc('AB'));
      final tokens = encode(_enc('AB'));
      expect(compressed.length).toBe(8 + tokens.length * 4);
      return const Pass();
    })
    ..add('serialisation/deserialise-round-trip', (ctx) {
      final tokens = <Token>[token(0, 65), token(1, 66)];
      final decoded = deserialiseTokens(serialiseTokens(tokens, 3));
      _expectTokensEqual(decoded.tokens, tokens);
      expect(decoded.originalLength).toBe(3);
      return const Pass();
    })
    ..add('serialisation/all-spec-vectors-survive-compress-decompress', (ctx) {
      for (final sample in <String>[
        '',
        'A',
        'ABCDE',
        'AAAAAAA',
        'ABABABAB',
        'AABCBBABC',
      ]) {
        expect(_roundTripString(sample)).toBe(sample);
      }
      return const Pass();
    })
    ..add('serialisation/compression-is-deterministic', (ctx) {
      final data = _enc('hello world test data repeated');
      expect(compress(data)).toEqual(compress(data));
      return const Pass();
    })
    ..add('serialisation/truncated-token-streams-rejected', (ctx) {
      _expectThrows<FormatException>(
        () => deserialiseTokens(
          Uint8List.fromList(<int>[0, 0, 0, 2, 0, 0, 0, 1, 0, 1]),
        ),
      );
      return const Pass();
    })
    ..add('serialisation/incomplete-headers-rejected', (ctx) {
      _expectThrows<FormatException>(
        () => deserialiseTokens(Uint8List.fromList(<int>[0, 0, 0, 2])),
      );
      return const Pass();
    })
    ..add('serialisation/trailing-bytes-beyond-token-stream-rejected', (ctx) {
      _expectThrows<FormatException>(
        () => deserialiseTokens(
          Uint8List.fromList(<int>[0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 65, 0, 99]),
        ),
      );
      return const Pass();
    })
    // =========================================================================
    // Behaviour
    // =========================================================================
    ..add('behaviour/repetitive-data-compresses', (ctx) {
      final data = _enc(List<String>.filled(1000, 'ABC').join());
      expect(compress(data).length).toBeLessThan(data.length);
      return const Pass();
    })
    ..add('behaviour/incompressible-data-does-not-expand-excessively', (ctx) {
      final data = Uint8List.fromList(
        List<int>.generate(256, (index) => index),
      );
      expect(compress(data).length).toBeLessThanOrEqual(4 * data.length + 10);
      return const Pass();
    })
    ..add('behaviour/single-byte-repetitions-compress-and-round-trip', (ctx) {
      final data = Uint8List.fromList(List<int>.filled(10000, 65));
      expect(compress(data).length).toBeLessThan(data.length);
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}

Uint8List _enc(String value) => Uint8List.fromList(utf8.encode(value));

String _roundTripString(String value) =>
    utf8.decode(decompress(compress(_enc(value))));
