import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_lzss/lzss.dart';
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
      expect(compress(Uint8List(0)))
          .toEqual(Uint8List.fromList(<int>[0, 0, 0, 0, 0, 0, 0, 0]));
      return const Pass();
    })
    ..add('spec-vectors/single-byte', (ctx) {
      final tokens = encode(_enc('A'));
      _expectTokensEqual(tokens, <Token>[literal(65)]);
      expect(decode(tokens, 1)).toEqual(_enc('A'));
      return const Pass();
    })
    ..add('spec-vectors/no-repetition-emits-literal-only-tokens', (ctx) {
      final tokens = encode(_enc('ABCDE'));
      _expectTokensEqual(tokens, <Token>[
        literal(65),
        literal(66),
        literal(67),
        literal(68),
        literal(69),
      ]);
      return const Pass();
    })
    ..add('spec-vectors/ababab-emits-two-literals-then-one-match', (ctx) {
      final tokens = encode(_enc('ABABAB'));
      _expectTokensEqual(
        tokens,
        <Token>[literal(65), literal(66), match(2, 4)],
      );
      expect(_roundTripString('ABABAB')).toBe('ABABAB');
      return const Pass();
    })
    ..add('spec-vectors/aaaaaaa-becomes-literal-and-overlapping-match', (ctx) {
      final tokens = encode(_enc('AAAAAAA'));
      _expectTokensEqual(tokens, <Token>[literal(65), match(1, 6)]);
      expect(_roundTripString('AAAAAAA')).toBe('AAAAAAA');
      return const Pass();
    })
    ..add('spec-vectors/aabcbbabc-keeps-mixed-literal-and-match-trace', (ctx) {
      final tokens = encode(_enc('AABCBBABC'));
      _expectTokensEqual(tokens, <Token>[
        literal(65),
        literal(65),
        literal(66),
        literal(67),
        literal(66),
        literal(66),
        match(5, 3),
      ]);
      expect(_roundTripString('AABCBBABC')).toBe('AABCBBABC');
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
    'ABABAB',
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
      final data = Uint8List.fromList(<int>[0, 1, 2, 0, 1, 2, 0, 1, 2]);
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    })
    ..add('round-trip/very-long-inputs-round-trip', (ctx) {
      final repeated = _enc(List<String>.filled(100, 'Hello, World! ').join());
      final suffix = Uint8List.fromList(
        List<int>.generate(256, (index) => index),
      );
      final data = Uint8List.fromList(<int>[...repeated, ...suffix]);
      expect(decompress(compress(data))).toEqual(data);
      return const Pass();
    })
    ..add('round-trip/custom-decompression-limit-allows-larger-payload', (ctx) {
      final data = _enc('hello');
      expect(decompress(compress(data), data.length)).toEqual(data);
      return const Pass();
    })
    // =========================================================================
    // Parameters
    // =========================================================================
    ..add('parameters/window-size-respected', (ctx) {
      final tokens = encode(_enc('ABCABCABCABC'), 3);
      for (final current in tokens.whereType<Match>()) {
        expect(current.offset).toBeLessThanOrEqual(3);
      }
      return const Pass();
    })
    ..add('parameters/max-match-respected', (ctx) {
      final tokens = encode(_enc('AAAAAAAAAA'), defaultWindowSize, 4, 3);
      for (final current in tokens.whereType<Match>()) {
        expect(current.length).toBeLessThanOrEqual(4);
      }
      return const Pass();
    })
    ..add('parameters/high-min-match-keeps-short-repeats-literal', (ctx) {
      final tokens = encode(
        _enc('ABABAB'),
        defaultWindowSize,
        defaultMaxMatch,
        10,
      );
      _expectTokensEqual(tokens, <Token>[
        literal(65),
        literal(66),
        literal(65),
        literal(66),
        literal(65),
        literal(66),
      ]);
      return const Pass();
    })
    ..add('parameters/invalid-encoder-parameters-rejected', (ctx) {
      _expectThrows<RangeError>(() => encode(_enc('abc'), 0));
      _expectThrows<RangeError>(() => encode(_enc('abc'), 1, 0));
      _expectThrows<RangeError>(() => encode(_enc('abc'), 1, 1, 0));
      return const Pass();
    })
    // =========================================================================
    // Token value semantics
    // =========================================================================
    ..add('token-value-semantics/literals-compare-by-value-and-tostring', (
      ctx,
    ) {
      expect(literal(65) == literal(65)).toBeTruthy();
      expect(literal(65).hashCode).toBe(literal(65).hashCode);
      expect(literal(65).toString()).toBe('Literal(byte: 65)');
      return const Pass();
    })
    ..add('token-value-semantics/matches-compare-by-value-and-tostring', (ctx) {
      expect(match(2, 4) == match(2, 4)).toBeTruthy();
      expect(match(2, 4).hashCode).toBe(match(2, 4).hashCode);
      expect(match(2, 4).toString()).toBe('Match(offset: 2, length: 4)');
      return const Pass();
    })
    // =========================================================================
    // Decode validation
    // =========================================================================
    ..add('decode-validation/negative-declared-lengths-rejected', (ctx) {
      _expectThrows<RangeError>(() => decode(<Token>[literal(65)], -2));
      return const Pass();
    })
    ..add('decode-validation/overlapping-match-decoding-supported', (ctx) {
      final tokens = <Token>[literal(65), match(1, 6)];
      expect(decode(tokens, 7)).toEqual(_enc('AAAAAAA'));
      return const Pass();
    })
    ..add('decode-validation/offset-beyond-produced-output-rejected', (ctx) {
      _expectThrows<FormatException>(() => decode(<Token>[match(1, 3)]));
      return const Pass();
    })
    ..add('decode-validation/zero-offset-rejected', (ctx) {
      _expectThrows<FormatException>(
        () => decode(<Token>[literal(65), match(0, 3)]),
      );
      return const Pass();
    })
    ..add('decode-validation/zero-match-length-rejected', (ctx) {
      _expectThrows<FormatException>(
        () => decode(<Token>[literal(65), match(1, 0)]),
      );
      return const Pass();
    })
    ..add('decode-validation/literal-bytes-outside-byte-range-rejected', (ctx) {
      _expectThrows<FormatException>(() => decode(<Token>[literal(256)]));
      return const Pass();
    })
    ..add('decode-validation/declared-lengths-too-small-rejected', (ctx) {
      _expectThrows<FormatException>(() => decode(<Token>[literal(65)], 0));
      return const Pass();
    })
    ..add('decode-validation/declared-lengths-too-large-rejected', (ctx) {
      _expectThrows<FormatException>(() => decode(<Token>[literal(65)], 2));
      return const Pass();
    })
    ..add('decode-validation/matches-overflowing-declared-length-rejected', (
      ctx,
    ) {
      _expectThrows<FormatException>(
        () => decode(<Token>[literal(65), match(1, 2)], 2),
      );
      return const Pass();
    })
    // =========================================================================
    // Serialisation
    // =========================================================================
    ..add('serialisation/wire-format-matches-cmp02-block-layout', (ctx) {
      expect(compress(_enc('ABABAB'))).toEqual(
        Uint8List.fromList(<int>[0, 0, 0, 6, 0, 0, 0, 1, 4, 65, 66, 0, 2, 4]),
      );
      return const Pass();
    })
    ..add('serialisation/deserialise-round-trip', (ctx) {
      final tokens = <Token>[literal(65), literal(66), match(2, 4)];
      final decoded = deserialiseTokens(serialiseTokens(tokens, 6));
      _expectTokensEqual(decoded.tokens, tokens);
      expect(decoded.originalLength).toBe(6);
      return const Pass();
    })
    ..add('serialisation/single-partial-final-block-accepted', (ctx) {
      final decoded = deserialiseTokens(
        Uint8List.fromList(<int>[0, 0, 0, 1, 0, 0, 0, 1, 0, 65]),
      );
      _expectTokensEqual(decoded.tokens, <Token>[literal(65)]);
      expect(decoded.originalLength).toBe(1);
      return const Pass();
    })
    ..add('serialisation/truncated-token-streams-rejected', (ctx) {
      _expectThrows<FormatException>(
        () => deserialiseTokens(
          Uint8List.fromList(<int>[0, 0, 0, 6, 0, 0, 0, 1, 4, 65, 66, 0, 2]),
        ),
      );
      return const Pass();
    })
    ..add('serialisation/incomplete-headers-rejected', (ctx) {
      _expectThrows<FormatException>(
        () => deserialiseTokens(Uint8List.fromList(<int>[0, 0, 0, 1])),
      );
      return const Pass();
    })
    ..add('serialisation/non-positive-decompression-limits-rejected', (ctx) {
      _expectThrows<RangeError>(
        () => deserialiseTokens(
          Uint8List.fromList(<int>[0, 0, 0, 0, 0, 0, 0, 0]),
          0,
        ),
      );
      _expectThrows<RangeError>(
        () => decompress(Uint8List.fromList(<int>[0, 0, 0, 0, 0, 0, 0, 0]), 0),
      );
      return const Pass();
    })
    ..add('serialisation/declared-empty-outputs-must-stay-empty', (ctx) {
      _expectThrows<FormatException>(
        () => deserialiseTokens(
          Uint8List.fromList(<int>[0, 0, 0, 0, 0, 0, 0, 1, 0]),
        ),
      );
      return const Pass();
    })
    ..add('serialisation/declared-block-counts-larger-than-payload-rejected', (
      ctx,
    ) {
      _expectThrows<FormatException>(
        () => deserialiseTokens(
          Uint8List.fromList(<int>[0, 0, 0, 1, 0, 0, 0, 2, 0, 65]),
        ),
      );
      return const Pass();
    })
    ..add('serialisation/missing-flag-bytes-for-declared-blocks-rejected', (
      ctx,
    ) {
      _expectThrows<FormatException>(
        () => deserialiseTokens(
          Uint8List.fromList(<int>[0, 0, 0, 1, 0, 0, 0, 1]),
        ),
      );
      return const Pass();
    })
    ..add('serialisation/blocks-ending-before-literal-byte-rejected', (ctx) {
      _expectThrows<FormatException>(
        () => deserialiseTokens(
          Uint8List.fromList(<int>[0, 0, 0, 2, 0, 0, 0, 1, 0, 65]),
        ),
      );
      return const Pass();
    })
    ..add('serialisation/decoded-lengths-exceeding-header-rejected', (ctx) {
      _expectThrows<FormatException>(
        () => deserialiseTokens(
          Uint8List.fromList(<int>[0, 0, 0, 1, 0, 0, 0, 1, 1, 0, 1, 2]),
        ),
      );
      return const Pass();
    })
    ..add('serialisation/decoded-lengths-short-of-header-rejected', (ctx) {
      _expectThrows<FormatException>(
        () => deserialiseTokens(
          Uint8List.fromList(<int>[0, 0, 0, 2, 0, 0, 0, 1, 0, 65]),
        ),
      );
      return const Pass();
    })
    ..add('serialisation/declared-output-lengths-above-cap-rejected', (ctx) {
      _expectThrows<FormatException>(
        () => deserialiseTokens(
          Uint8List.fromList(<int>[0, 0, 0, 5, 0, 0, 0, 0]),
          4,
        ),
      );
      _expectThrows<FormatException>(
        () => decompress(Uint8List.fromList(<int>[0, 0, 0, 5, 0, 0, 0, 0]), 4),
      );
      return const Pass();
    })
    ..add('serialisation/invalid-serialised-matches-rejected', (ctx) {
      _expectThrows<FormatException>(
        () => serialiseTokens(<Token>[match(0, 3)], 3),
      );
      _expectThrows<FormatException>(
        () => serialiseTokens(<Token>[match(1, 0)], 1),
      );
      _expectThrows<RangeError>(
        () => serialiseTokens(<Token>[literal(65)], -1),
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
      expect(compress(data).length).toBeLessThanOrEqual(2 * data.length + 64);
      return const Pass();
    })
    ..add('behaviour/compression-is-deterministic', (ctx) {
      final data = _enc('hello world test data repeated');
      expect(compress(data)).toEqual(compress(data));
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}

Uint8List _enc(String value) => Uint8List.fromList(utf8.encode(value));

String _roundTripString(String value) =>
    utf8.decode(decompress(compress(_enc(value))));
