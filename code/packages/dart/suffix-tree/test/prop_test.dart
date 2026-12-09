/// Property tests for `coding_adventures_suffix_tree`,
/// using the in-lane `pbt` package: search/count models,
/// suffix order, and substring models — all with fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_suffix_tree/suffix_tree.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

/// Scalar code points: ASCII-heavy with BMP and astral
/// coverage, never surrogates.
Gen<String> _textGen() {
  final ascii = Gen.integer(_b(0x20), _b(0x7e));
  final bmp = Gen.integer(_b(0), _b(0xd7ff));
  final astral = Gen.integer(_b(0x10000), _b(0x10ffff));
  final scalar = Gen.oneOf([ascii, ascii, bmp, astral]);
  return Gen((rng) => String.fromCharCodes(
      Gen.list(0, 10, scalar).sample(rng).map((c) => c.toInt())));
}

/// Small-alphabet strings where repeats are likely.
Gen<String> _repeatGen() {
  final scalar = Gen.oneOf([
    Gen.integer(_b(97), _b(99)),
    Gen.integer(_b(97), _b(99)),
    Gen.integer(_b(0), _b(0xd7ff)),
  ]);
  return Gen((rng) => String.fromCharCodes(
      Gen.list(0, 12, scalar).sample(rng).map((c) => c.toInt())));
}

List<int> _scalars(String text) => text.runes.toList();

List<int> _modelSearch(String text, String pattern) {
  final t = _scalars(text);
  final p = _scalars(pattern);
  if (p.isEmpty) {
    return [for (var i = 0; i <= t.length; i++) i];
  }
  final out = <int>[];
  for (var start = 0; start + p.length <= t.length; start++) {
    var match = true;
    for (var i = 0; i < p.length; i++) {
      if (t[start + i] != p[i]) {
        match = false;
        break;
      }
    }
    if (match) {
      out.add(start);
    }
  }
  return out;
}

bool _sameInts(List<int> a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

void main() {
  group('properties', () {
    test('search matches the index model', () {
      final gen = Gen.tuple2(_textGen(), _textGen());
      _check(
        'search model',
        checkProperty<(String, String)>(
          _b(14301),
          PbtOptions(numTests: 400, seed: _b(14301)),
          (rng) => gen.sample(rng),
          (t) {
            final tree = SuffixTree.build(t.$1);
            final found = tree.search(t.$2);
            if (!_sameInts(found, _modelSearch(t.$1, t.$2))) {
              return false;
            }
            if (tree.countOccurrences(t.$2) != found.length) {
              return false;
            }
            return tree.nodeCount() == 1 + _scalars(t.$1).length;
          },
        ),
      );
    });

    test('suffixes list every tail in order', () {
      _check(
        'suffix order',
        checkProperty<String>(
          _b(14302),
          PbtOptions(numTests: 400, seed: _b(14302)),
          (rng) => _repeatGen().sample(rng),
          (text) {
            final runes = _scalars(text);
            final expected = [
              for (var i = 0; i < runes.length; i++)
                String.fromCharCodes(runes.sublist(i))
            ];
            final actual = SuffixTree.build(text).allSuffixes();
            if (actual.length != expected.length) {
              return false;
            }
            for (var i = 0; i < actual.length; i++) {
              if (actual[i] != expected[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('repeated substrings occur twice and are maximal', () {
      _check(
        'repeated maximality',
        checkProperty<String>(
          _b(14303),
          PbtOptions(numTests: 200, seed: _b(14303)),
          (rng) => _repeatGen().sample(rng),
          (text) {
            final tree = SuffixTree.build(text);
            final best = tree.longestRepeatedSubstring();
            if (best.isEmpty) {
              // No repeated scalar at all.
              final runes = _scalars(text);
              return runes.toSet().length == runes.length;
            }
            if (tree.countOccurrences(best) < 2) {
              return false;
            }
            // Every longer scalar slice occurs at most once.
            final runes = _scalars(text);
            final bestLen = _scalars(best).length;
            for (var len = bestLen + 1; len <= runes.length; len++) {
              for (var start = 0; start + len <= runes.length; start++) {
                final candidate = String.fromCharCodes(
                  runes.sublist(start, start + len),
                );
                if (tree.countOccurrences(candidate) >= 2) {
                  return false;
                }
              }
            }
            return true;
          },
        ),
      );
    });

    test('common substrings are shared and maximal', () {
      final gen = Gen.tuple2(_repeatGen(), _repeatGen());
      _check(
        'common maximality',
        checkProperty<(String, String)>(
          _b(14304),
          PbtOptions(numTests: 200, seed: _b(14304)),
          (rng) => gen.sample(rng),
          (t) {
            final shared = longestCommonSubstring(t.$1, t.$2);
            final a = _scalars(t.$1);
            final b = _scalars(t.$2);
            bool contains(List<int> hay, List<int> needle) {
              if (needle.isEmpty) {
                return true;
              }
              outer:
              for (var i = 0; i + needle.length <= hay.length; i++) {
                for (var j = 0; j < needle.length; j++) {
                  if (hay[i + j] != needle[j]) {
                    continue outer;
                  }
                }
                return true;
              }
              return false;
            }

            final found = _scalars(shared);
            if (!contains(a, found) || !contains(b, found)) {
              return false;
            }
            // No longer shared slice exists.
            final limit = a.length < b.length ? a.length : b.length;
            for (var len = found.length + 1; len <= limit; len++) {
              for (var i = 0; i + len <= a.length; i++) {
                if (contains(b, a.sublist(i, i + len))) {
                  return false;
                }
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
