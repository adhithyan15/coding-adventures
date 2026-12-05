/// Property tests for `coding_adventures_bit_blaster`, using the
/// in-lane `pbt` package: arithmetic against BigInt oracles,
/// shift/concat/extract identities, comparison agreement, and
/// Tseitin functionality — all with fixed seeds.
library;

import 'package:coding_adventures_bit_blaster/bit_blaster.dart';
import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart' as sat;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _mask(int w) => (BigInt.one << w) - BigInt.one;

/// Evaluates a bit-vector on an explicit input assignment.
BigInt _value(Aig g, BitVec v, List<bool> inputs) {
  var sum = BigInt.zero;
  for (var i = 0; i < v.bits.length; i++) {
    if (g.eval(v.bits[i], inputs)) {
      sum += BigInt.one << i;
    }
  }
  return sum;
}

void main() {
  group('properties', () {
    test('add sub mul match bigint arithmetic', () {
      final gen = Gen.tuple3(
          Gen.integer(BigInt.from(1), BigInt.from(12)),
          Gen.integer(BigInt.zero, (BigInt.one << 64) - BigInt.one),
          Gen.integer(BigInt.zero, (BigInt.one << 64) - BigInt.one));
      _check(
        'arithmetic',
        checkProperty<(BigInt, BigInt, BigInt)>(
          BigInt.from(2701),
          PbtOptions(numTests: 200, seed: BigInt.from(2701)),
          (rng) => gen.sample(rng),
          (input) {
            final w = input.$1.toInt();
            final a = input.$2 & _mask(w);
            final b = input.$3 & _mask(w);
            final g = Aig();
            final va = BitVec.constant(w, a);
            final vb = BitVec.constant(w, b);
            if (_value(g, add(g, va, vb), []) != (a + b) & _mask(w)) {
              return false;
            }
            if (_value(g, sub(g, va, vb), []) != (a - b) & _mask(w)) {
              return false;
            }
            if (_value(g, mul(g, va, vb), []) != (a * b) & _mask(w)) {
              return false;
            }
            return _value(g, neg(g, va), []) == (-a) & _mask(w);
          },
        ),
      );
    });

    test('shifts match the reference semantics', () {
      final gen = Gen.tuple3(
          Gen.integer(BigInt.from(1), BigInt.from(12)),
          Gen.integer(BigInt.zero, (BigInt.one << 64) - BigInt.one),
          Gen.integer(BigInt.zero, BigInt.from(20)));
      _check(
        'shifts',
        checkProperty<(BigInt, BigInt, BigInt)>(
          BigInt.from(2702),
          PbtOptions(numTests: 200, seed: BigInt.from(2702)),
          (rng) => gen.sample(rng),
          (input) {
            final w = input.$1.toInt();
            final a = input.$2 & _mask(w);
            final k = input.$3.toInt();
            final g = Aig();
            final va = BitVec.constant(w, a);
            final wantShl = k >= w ? BigInt.zero : ((a << k) & _mask(w));
            if (_value(g, shlConst(va, k), []) != wantShl) {
              return false;
            }
            final wantLshr = k >= w ? BigInt.zero : a >> k;
            if (_value(g, lshrConst(va, k), []) != wantLshr) {
              return false;
            }
            final sign = ((a >> (w - 1)) & BigInt.one) == BigInt.one;
            final wantAshr = k >= w
                ? (sign ? _mask(w) : BigInt.zero)
                : _signExtend(a >> k, w - k, sign, w);
            if (_value(g, ashrConst(va, k), []) != wantAshr) {
              return false;
            }
            // Variable shifts shift by the amount's value (k mod
            // 2^w), not by k itself.
            final kk = (BigInt.from(k) & _mask(w)).toInt();
            final wantShlV = kk >= w ? BigInt.zero : ((a << kk) & _mask(w));
            final wantLshrV = kk >= w ? BigInt.zero : a >> kk;
            final signV = ((a >> (w - 1)) & BigInt.one) == BigInt.one;
            final wantAshrV = kk >= w
                ? (signV ? _mask(w) : BigInt.zero)
                : _signExtend(a >> kk, w - kk, signV, w);
            final vk = BitVec.constant(w, BigInt.from(k));
            return _value(g, shl(g, va, vk), []) == wantShlV &&
                _value(g, lshr(g, va, vk), []) == wantLshrV &&
                _value(g, ashr(g, va, vk), []) == wantAshrV;
          },
        ),
      );
    });

    test('concat extract round trips', () {
      final gen = Gen.tuple2(Gen.integer(BigInt.from(1), BigInt.from(12)),
          Gen.integer(BigInt.zero, (BigInt.one << 64) - BigInt.one));
      _check(
        'concat/extract',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(2703),
          PbtOptions(numTests: 150, seed: BigInt.from(2703)),
          (rng) => gen.sample(rng),
          (input) {
            final w = input.$1.toInt();
            final a = input.$2 & _mask(w);
            final g = Aig();
            final va = BitVec.constant(w, a);
            for (var lo = 0; lo < w; lo++) {
              for (var hi = lo; hi < w; hi++) {
                final got = _value(g, extract(va, hi, lo), []);
                if (got != (a >> lo) & _mask(hi - lo + 1)) {
                  return false;
                }
              }
            }
            for (var k = 1; k < w; k++) {
              final hi = extract(va, w - 1, k);
              final lo = extract(va, k - 1, 0);
              if (_value(g, concat(hi, lo), []) != a) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('comparisons agree with bigint order', () {
      final gen = Gen.tuple3(
          Gen.integer(BigInt.from(1), BigInt.from(10)),
          Gen.integer(BigInt.zero, (BigInt.one << 64) - BigInt.one),
          Gen.integer(BigInt.zero, (BigInt.one << 64) - BigInt.one));
      _check(
        'comparisons',
        checkProperty<(BigInt, BigInt, BigInt)>(
          BigInt.from(2704),
          PbtOptions(numTests: 200, seed: BigInt.from(2704)),
          (rng) => gen.sample(rng),
          (input) {
            final w = input.$1.toInt();
            final a = input.$2 & _mask(w);
            final b = input.$3 & _mask(w);
            final g = Aig();
            final va = BitVec.constant(w, a);
            final vb = BitVec.constant(w, b);
            bool ev(Edge e) => g.eval(e, []);
            if (ev(eq(g, va, vb)) != (a == b)) {
              return false;
            }
            if (ev(ult(g, va, vb)) != (a < b)) {
              return false;
            }
            if (ev(ule(g, va, vb)) != (a <= b)) {
              return false;
            }
            final sa = _signed(a, w), sb = _signed(b, w);
            if (ev(slt(g, va, vb)) != (sa < sb)) {
              return false;
            }
            if (ev(sle(g, va, vb)) != (sa <= sb)) {
              return false;
            }
            final m = ite(g, ult(g, va, vb), va, vb);
            return _value(g, m, []) == (a < b ? a : b);
          },
        ),
      );
    });

    test('tseitin models match simulation', () {
      final gen = Gen.tuple2(Gen.integer(BigInt.from(1), BigInt.from(6)),
          Gen.integer(BigInt.zero, (BigInt.one << 36) - BigInt.one));
      _check(
        'tseitin functionality',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(2705),
          PbtOptions(numTests: 100, seed: BigInt.from(2705)),
          (rng) => gen.sample(rng),
          (input) {
            final w = input.$1.toInt();
            final g = Aig();
            final va = BitVec.input(g, w);
            final vb = BitVec.input(g, w);
            final out = add(g, va, vb).bits;
            final solver = sat.Solver();
            final t = Tseitin();
            final sink = SolverSink(solver);
            final outLits = [for (final e in out) t.lit(g, e, sink)];
            final inLits = [
              for (var i = 0; i < 2 * w; i++) t.lit(g, g.inputEdge(i)!, sink)
            ];
            final a = (input.$2 & _mask(w)).toInt();
            final b = ((input.$2 >> w) & _mask(w)).toInt();
            final fixed = <sat.Lit>[];
            for (var i = 0; i < w; i++) {
              fixed.add(a >> i & 1 == 1 ? inLits[i] : inLits[i].negate());
              fixed.add(
                  b >> i & 1 == 1 ? inLits[w + i] : inLits[w + i].negate());
            }
            if (solver.solveWithAssumptions(fixed) != sat.SolveResult.Sat) {
              return false;
            }
            final m = solver.model();
            var got = BigInt.zero;
            for (var i = 0; i < outLits.length; i++) {
              final l = outLits[i];
              if (m[l.variable.index] != l.isNegated()) {
                got += BigInt.one << i;
              }
            }
            return got == (BigInt.from(a) + BigInt.from(b)) & _mask(w);
          },
        ),
      );
    });
  });
}

BigInt _signed(BigInt x, int w) =>
    ((x >> (w - 1)) & BigInt.one) == BigInt.one ? x - (BigInt.one << w) : x;

/// [v] (`w - k` significant bits) sign-extended to [w] bits.
BigInt _signExtend(BigInt v, int kept, bool sign, int w) {
  var out = v & ((BigInt.one << kept) - BigInt.one);
  if (sign) {
    out |= _mask(w) ^ ((BigInt.one << kept) - BigInt.one);
  }
  return out;
}
