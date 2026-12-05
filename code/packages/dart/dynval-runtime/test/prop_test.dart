/// Property tests for `coding_adventures_dynval_runtime`, using
/// the in-lane `pbt` package: value codec laws, list model
/// agreement, string model agreement, intern laws, and arithmetic
/// model agreement — all with fixed seeds.
library;

import 'dart:convert';

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<BigInt> _smallInt() => Gen.integer(BigInt.from(-500), BigInt.from(500));

Gen<BigInt> _u32() => Gen.integer(BigInt.zero, BigInt.from(0xFFFFFFFF));

LispyValue _i(int n) => LispyValue.fromInt(n);

void main() {
  group('properties', () {
    test('value codec laws hold', () {
      final gen = Gen.tuple2(_smallInt(), _u32());
      _check(
        'value codec',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(4501),
          PbtOptions(numTests: 300, seed: BigInt.from(4501)),
          (rng) => gen.sample(rng),
          (t) {
            final n = t.$1.toInt();
            final v = _i(n);
            if (v.asInt() != n || !v.isInt() || v.tag() != tagInt) {
              return false;
            }
            final id = SymbolId(t.$2.toInt());
            final s = LispyValue.symbol(id);
            if (s.asSymbol() != id || !s.isSymbol()) {
              return false;
            }
            // Tag predicates partition tag space: exactly one of
            // the six concrete predicates holds per tag value.
            for (var tag = 0; tag < 8; tag++) {
              final w = LispyValue.fromRawBits(tag);
              final hits = [
                w.isInt(),
                w.isNil(),
                w.isTrue(),
                w.isFalse(),
                w.isSymbol(),
                w.isHeap(),
              ].where((b) => b).length;
              // Reserved tags (4, 6) satisfy none; the rest exactly one.
              if (tag == 4 || tag == 6) {
                if (hits != 0) {
                  return false;
                }
              } else if (hits != 1) {
                return false;
              }
            }
            return LispyValue.nil.asInt() == null &&
                LispyValue.trueValue.asInt() == null &&
                v.asSymbol() == null &&
                v.asHeapAddress() == null &&
                v.bits == ((n << 3) | tagInt);
          },
        ),
      );
    });

    test('list model agreement holds', () {
      final gen = Gen.list(0, 8, _smallInt());
      _check(
        'list model',
        checkProperty<List<BigInt>>(
          BigInt.from(4502),
          PbtOptions(numTests: 200, seed: BigInt.from(4502)),
          (rng) => gen.sample(rng),
          (nums) {
            final xs = [for (final b in nums) b.toInt()];
            final lst = builtins.list([for (final x in xs) _i(x)]);
            if (builtins.listP([lst]) != LispyValue.trueValue) {
              return false;
            }
            if (builtins.length([lst]) != _i(xs.length)) {
              return false;
            }
            for (var j = 0; j < xs.length; j++) {
              if (builtins.listRef([lst, _i(j)]) != _i(xs[j])) {
                return false;
              }
            }
            final rev = builtins.reverse([lst]);
            for (var j = 0; j < xs.length; j++) {
              if (builtins.listRef([rev, _i(j)]) != _i(xs[xs.length - 1 - j])) {
                return false;
              }
            }
            final mid = xs.length ~/ 2;
            final a =
                builtins.list([for (final x in xs.sublist(0, mid)) _i(x)]);
            final b = builtins.list([for (final x in xs.sublist(mid)) _i(x)]);
            final cat = builtins.append([a, b]);
            if (builtins.length([cat]) != _i(xs.length)) {
              return false;
            }
            for (var j = 0; j < xs.length; j++) {
              if (builtins.listRef([cat, _i(j)]) != _i(xs[j])) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('string model agreement holds', () {
      // Valid-UTF-8 strings (from Dart strings) agree with the
      // Dart string model on length/ref/substring/append/compare.
      final gen = Gen.tuple2(
        Gen.list(0, 12, Gen.integer(BigInt.from(1), BigInt.from(2000))),
        Gen.list(0, 12, Gen.integer(BigInt.from(1), BigInt.from(2000))),
      );
      _check(
        'string model',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(4503),
          PbtOptions(numTests: 200, seed: BigInt.from(4503)),
          (rng) => gen.sample(rng),
          (t) {
            String clean(List<BigInt> cps) => String.fromCharCodes([
                  for (final c in cps)
                    // Skip surrogate range (unpaired surrogates are
                    // out of contract).
                    if (c.toInt() < 0xD800 || c.toInt() > 0xDFFF) c.toInt()
                ]);
            final s1 = clean(t.$1), s2 = clean(t.$2);
            final v1 = allocString(utf8.encode(s1));
            final v2 = allocString(utf8.encode(s2));
            if (builtins.stringLength([v1]) != _i(s1.runes.length)) {
              return false;
            }
            if (s1.isNotEmpty) {
              final k = s1.runes.length ~/ 2;
              if (builtins.stringRef([v1, _i(k)]) !=
                  _i(s1.runes.elementAt(k))) {
                return false;
              }
              final sub = builtins.substring([v1, _i(0), _i(k)]);
              final want = String.fromCharCodes(s1.runes.take(k));
              if (utf8.decode(stringBytes(sub)!) != want) {
                return false;
              }
            }
            final cat = builtins.stringAppend([v1, v2]);
            if (utf8.decode(stringBytes(cat)!) != s1 + s2) {
              return false;
            }
            final cmp = s1.compareTo(s2);
            if ((builtins.stringEqP([v1, v2]) == LispyValue.trueValue) !=
                (cmp == 0)) {
              return false;
            }
            // Byte order vs Dart lexicographic order agree on
            // valid UTF-8 (UTF-8 preserves code-point order).
            if ((builtins.stringLtP([v1, v2]) == LispyValue.trueValue) !=
                (cmp < 0)) {
              return false;
            }
            return (builtins.stringGtP([v1, v2]) == LispyValue.trueValue) ==
                (cmp > 0);
          },
        ),
      );
    });

    test('intern laws hold', () {
      final gen = Gen.list(0, 6, Gen.integer(BigInt.zero, BigInt.from(999)));
      _check(
        'intern laws',
        checkProperty<List<BigInt>>(
          BigInt.from(4504),
          PbtOptions(numTests: 200, seed: BigInt.from(4504)),
          (rng) => gen.sample(rng),
          (seeds) {
            final names = [for (final s in seeds) 'prop_intern_${s.toInt()}'];
            final ids = [for (final n in names) intern(n)];
            // Idempotent re-intern.
            for (var k = 0; k < names.length; k++) {
              if (intern(names[k]) != ids[k]) {
                return false;
              }
            }
            // Round-trip + distinctness + never NONE.
            final seen = <SymbolId>{};
            for (var k = 0; k < names.length; k++) {
              if (nameOf(ids[k]) != names[k]) {
                return false;
              }
              if (ids[k] == SymbolId.none) {
                return false;
              }
              seen.add(ids[k]);
            }
            return seen.length == names.toSet().length;
          },
        ),
      );
    });

    test('arithmetic agrees with BigInt', () {
      final gen = Gen.list(0, 4, _smallInt());
      _check(
        'arithmetic model',
        checkProperty<List<BigInt>>(
          BigInt.from(4505),
          PbtOptions(numTests: 300, seed: BigInt.from(4505)),
          (rng) => gen.sample(rng),
          (nums) {
            final xs = [for (final b in nums) b.toInt()];
            final vs = [for (final x in xs) _i(x)];
            // add
            final sum =
                xs.fold<BigInt>(BigInt.zero, (a, b) => a + BigInt.from(b));
            try {
              final got = builtins.add(vs);
              if (got.asInt() != sum.toInt()) {
                return false;
              }
            } on TypeError {
              if (sum >= BigInt.from(minImmediateInt) &&
                  sum <= BigInt.from(maxImmediateInt)) {
                return false; // must not throw in range
              }
            }
            // mul
            final prod =
                xs.fold<BigInt>(BigInt.one, (a, b) => a * BigInt.from(b));
            try {
              final got = builtins.mul(vs);
              if (got.asInt() != prod.toInt()) {
                return false;
              }
            } on TypeError {
              if (prod >= BigInt.from(minImmediateInt) &&
                  prod <= BigInt.from(maxImmediateInt)) {
                return false;
              }
            }
            // comparisons
            if (xs.length == 2) {
              final a = xs[0], b = xs[1];
              if ((builtins.eq(vs) == LispyValue.trueValue) != (a == b)) {
                return false;
              }
              if ((builtins.lt(vs) == LispyValue.trueValue) != (a < b)) {
                return false;
              }
              if ((builtins.gt(vs) == LispyValue.trueValue) != (a > b)) {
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
