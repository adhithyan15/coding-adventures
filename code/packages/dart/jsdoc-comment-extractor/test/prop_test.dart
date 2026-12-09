/// Property tests for `coding_adventures_jsdoc_comment_extractor`,
/// using the in-lane `pbt` package: the whitespace table over
/// every scalar, span well-formedness, determinism, and inner
/// invariants — all with fixed seeds.
library;

import 'package:coding_adventures_jsdoc_comment_extractor/jsdoc_comment_extractor.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

/// Rust `White_Space` (`char::is_whitespace`), spelled as ranges.
bool _rustWs(int c) =>
    (c >= 0x09 && c <= 0x0D) ||
    c == 0x20 ||
    c == 0x85 ||
    c == 0xA0 ||
    c == 0x1680 ||
    (c >= 0x2000 && c <= 0x200A) ||
    c == 0x2028 ||
    c == 0x2029 ||
    c == 0x202F ||
    c == 0x205F ||
    c == 0x3000;

void main() {
  group('properties', () {
    test('whitespace_table_matches_rust_for_every_scalar', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(0x10FFFF));
      _check(
        'ws-table',
        checkProperty<BigInt>(
          BigInt.from(8301),
          PbtOptions(numTests: 2000, seed: BigInt.from(8301)),
          (rng) => gen.sample(rng),
          (k) {
            final c = k.toInt();
            // Surrogates are not scalars; both sides agree they
            // are not whitespace (the lane never queries them as
            // runes... except lone ones, which still return false).
            return isRustWhitespace(c) == _rustWs(c);
          },
        ),
      );
    });

    test('rust_trim_strips_exactly_the_table', () {
      final gen = Gen.list(0, 8, Gen.integer(BigInt.zero, BigInt.from(0x2FFF)));
      _check(
        'trim-table',
        checkProperty<List<BigInt>>(
          BigInt.from(8302),
          PbtOptions(numTests: 500, seed: BigInt.from(8302)),
          (rng) => gen.sample(rng),
          (codes) {
            // Skip surrogate halves: not valid scalars.
            final runes = <int>[];
            for (final b in codes) {
              final c = b.toInt();
              if (c >= 0xD800 && c <= 0xDFFF) {
                return true;
              }
              runes.add(c);
            }
            final s = String.fromCharCodes(runes);
            String expected(String x, bool left, bool right) {
              final r = x.runes.toList();
              var a = 0;
              var b = r.length;
              if (left) {
                while (a < b && _rustWs(r[a])) {
                  a++;
                }
              }
              if (right) {
                while (b > a && _rustWs(r[b - 1])) {
                  b--;
                }
              }
              return String.fromCharCodes(r, a, b);
            }

            return rustTrim(s) == expected(s, true, true) &&
                rustTrimStart(s) == expected(s, true, false);
          },
        ),
      );
    });

    test('spans_are_well_formed_and_ordered', () {
      final gen = Gen.list(0, 60, Gen.integer(BigInt.zero, BigInt.from(127)));
      _check(
        'spans',
        checkProperty<List<BigInt>>(
          BigInt.from(8303),
          PbtOptions(numTests: 300, seed: BigInt.from(8303)),
          (rng) => gen.sample(rng),
          (codes) {
            final src =
                String.fromCharCodes([for (final b in codes) b.toInt()]);
            final comments = extractBlockComments(src);
            var prevEnd = 0;
            for (final c in comments) {
              if (c.span.start < prevEnd ||
                  c.span.end <= c.span.start ||
                  c.anchorByte != c.span.start) {
                return false;
              }
              prevEnd = c.span.end;
            }
            return true;
          },
        ),
      );
    });

    test('extraction_is_deterministic', () {
      final gen = Gen.list(0, 80, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(8304),
          PbtOptions(numTests: 300, seed: BigInt.from(8304)),
          (rng) => gen.sample(rng),
          (codes) {
            // Latin-1 bytes decode 1:1 to scalars (no surrogates).
            final src =
                String.fromCharCodes([for (final b in codes) b.toInt()]);
            final a = extractBlockComments(src);
            final b = extractBlockComments(src);
            if (a.length != b.length) {
              return false;
            }
            for (var i = 0; i < a.length; i++) {
              if (a[i] != b[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
