/// Property tests for `coding_adventures_http1_empty_trailer_section`,
/// using the in-lane `pbt` package: the two-byte decision model,
/// decoding determinism, split exactness, and fixed renderings —
/// all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_empty_trailer_section/http1_empty_trailer_section.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _tryDecode(Uint8List encoded) {
  try {
    return decodeHttp1EmptyTrailerSection(encoded);
  } on Http1EmptyTrailerSectionError catch (e) {
    return e;
  }
}

/// Structural equality: values carry no `==` (like the
/// reference, which derives no `PartialEq` for them), so
/// determinism compares field by field.
bool _sameDecode(Object a, Object b) {
  if (a is Http1EmptyTrailerSection && b is Http1EmptyTrailerSection) {
    return a.encodedSection.length == b.encodedSection.length &&
        a.remainder.length == b.remainder.length;
  }
  return a == b;
}

const _messages = [
  'incomplete HTTP empty trailer section',
  'invalid HTTP empty trailer-section line ending',
  'HTTP trailer fields are unsupported',
];

void main() {
  group('properties', () {
    test('two_byte_prefix_decides_the_outcome', () {
      final gen = Gen.list(0, 8, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'prefix-model',
        checkProperty<List<BigInt>>(
          BigInt.from(9201),
          PbtOptions(numTests: 500, seed: BigInt.from(9201)),
          (rng) => gen.sample(rng),
          (bytes) {
            final input = [for (final b in bytes) b.toInt()];
            final result = _tryDecode(Uint8List.fromList(input));
            if (input.isEmpty || (input.length == 1 && input[0] == 0x0d)) {
              return result is IncompleteSection;
            }
            if (input[0] == 0x0a) {
              return result is InvalidLineEnding;
            }
            if (input[0] != 0x0d) {
              return result is TrailerFieldsUnsupported;
            }
            if (input.length < 2) {
              return result is IncompleteSection;
            }
            if (input[1] != 0x0a) {
              return result is InvalidLineEnding;
            }
            return result is Http1EmptyTrailerSection;
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(9202),
          PbtOptions(numTests: 300, seed: BigInt.from(9202)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final a = _tryDecode(encoded);
            final b = _tryDecode(encoded);
            return _sameDecode(a, b);
          },
        ),
      );
    });

    test('accepted_splits_are_exact', () {
      final gen = Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'split-model',
        checkProperty<List<BigInt>>(
          BigInt.from(9203),
          PbtOptions(numTests: 300, seed: BigInt.from(9203)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final result = _tryDecode(encoded);
            if (result is! Http1EmptyTrailerSection) {
              return true;
            }
            return result.encodedSection.length == 2 &&
                result.encodedSection[0] == 0x0d &&
                result.encodedSection[1] == 0x0a &&
                result.remainder.length == encoded.length - 2;
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final gen = Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'fixed-text',
        checkProperty<List<BigInt>>(
          BigInt.from(9204),
          PbtOptions(numTests: 300, seed: BigInt.from(9204)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final result = _tryDecode(encoded);
            if (result is Http1EmptyTrailerSection) {
              return result.toString() ==
                  'Http1EmptyTrailerSection { encoded_section: "[REDACTED]", '
                      'remainder: "[REDACTED]" }';
            }
            if (result is! Http1EmptyTrailerSectionError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
