/// Every operation, every width up to 8, every pair of operands
/// (2 tests).
///
/// Circuits are checked against plain integer arithmetic by
/// simulating the AIG 64 patterns at a time. Widths 9–64 get random
/// operands.
library;

import 'package:coding_adventures_bit_blaster/bit_blaster.dart';
import 'package:test/test.dart';

import 'oracle.dart';

typedef VecOp = BitVec Function(Aig, BitVec, BitVec);
typedef BoolOp = Edge Function(Aig, BitVec, BitVec);
typedef Reference = BigInt Function(BigInt, BigInt, int);

/// The operations returning bit-vectors, with their reference
/// semantics.
List<(String, VecOp, Reference)> vectorOps() => [
      ('and', and, (a, b, _) => a & b),
      ('or', or, (a, b, _) => a | b),
      ('xor', xor, (a, b, _) => a ^ b),
      ('not', (g, a, b) => not(a), (a, _, w) => ~a & mask(w)),
      ('add', add, (a, b, w) => (a + b) & mask(w)),
      ('sub', sub, (a, b, w) => (a - b) & mask(w)),
      ('neg', (g, a, b) => neg(g, a), (a, _, w) => (-a) & mask(w)),
      ('mul', mul, (a, b, w) => (a * b) & mask(w)),
      (
        'shl',
        shl,
        (a, s, w) {
          final k = s < BigInt.from(w) ? s.toInt() : null;
          return k == null ? BigInt.zero : ((a << k) & mask(w));
        }
      ),
      (
        'lshr',
        lshr,
        (a, s, w) {
          final k = s < BigInt.from(w) ? s.toInt() : null;
          return k == null ? BigInt.zero : a >> k;
        }
      ),
      (
        'ashr',
        ashr,
        (a, s, w) {
          if (s >= BigInt.from(w)) {
            return fromSigned(signed(a, w) >> (w - 1), w);
          }
          return fromSigned(signed(a, w) >> s.toInt(), w);
        }
      ),
      (
        'ite(a<b)',
        (g, a, b) {
          final c = ult(g, a, b);
          return ite(g, c, a, b);
        },
        (a, b, _) => a < b ? a : b,
      ),
    ];

/// The operations returning Booleans.
List<(String, BoolOp, Reference)> boolOps() => [
      ('eq', eq, (a, b, _) => a == b ? BigInt.one : BigInt.zero),
      ('ult', ult, (a, b, _) => a < b ? BigInt.one : BigInt.zero),
      ('ule', ule, (a, b, _) => a <= b ? BigInt.one : BigInt.zero),
      ('ugt', ugt, (a, b, _) => a > b ? BigInt.one : BigInt.zero),
      ('uge', uge, (a, b, _) => a >= b ? BigInt.one : BigInt.zero),
      (
        'slt',
        slt,
        (a, b, w) => signed(a, w) < signed(b, w) ? BigInt.one : BigInt.zero
      ),
      (
        'sle',
        sle,
        (a, b, w) => signed(a, w) <= signed(b, w) ? BigInt.one : BigInt.zero
      ),
      (
        'sgt',
        sgt,
        (a, b, w) => signed(a, w) > signed(b, w) ? BigInt.one : BigInt.zero
      ),
      (
        'sge',
        sge,
        (a, b, w) => signed(a, w) >= signed(b, w) ? BigInt.one : BigInt.zero
      ),
    ];

/// Builds the circuit for one operation at width [w]; returns the
/// AIG and the output edges (one edge for Boolean operations).
(Aig, List<Edge>) build(int w, VecOp? vecOp, BoolOp? boolOp) {
  final g = Aig();
  final a = BitVec.input(g, w);
  final b = BitVec.input(g, w);
  if (vecOp != null) {
    return (g, vecOp(g, a, b).bits);
  }
  return (g, [boolOp!(g, a, b)]);
}

/// Evaluates the circuit on a batch of up to 64 operand pairs.
List<BigInt> runBatch(
    Aig g, List<Edge> out, int w, List<(BigInt, BigInt)> pairs) {
  final inputs = List<int>.filled(2 * w, 0);
  for (var p = 0; p < pairs.length; p++) {
    final (a, b) = pairs[p];
    for (var i = 0; i < w; i++) {
      if (((a >> i) & BigInt.one) == BigInt.one) {
        inputs[i] |= 1 << p;
      }
      if (((b >> i) & BigInt.one) == BigInt.one) {
        inputs[w + i] |= 1 << p;
      }
    }
  }
  final values = g.simulate(inputs);
  return [
    for (var p = 0; p < pairs.length; p++)
      [
        for (var i = 0; i < out.length; i++)
          if ((edgeValue(values, out[i]) >> p & 1) == 1) BigInt.one << i
      ].fold(BigInt.zero, (x, y) => x + y)
  ];
}

int checkAll(int w, List<(BigInt, BigInt)> pairs) {
  var checked = 0;
  final cases = <(String, VecOp?, BoolOp?, Reference)>[
    for (final (n, f, r) in vectorOps()) (n, f, null, r),
    for (final (n, f, r) in boolOps()) (n, null, f, r),
  ];
  for (final (name, vf, bf, reference) in cases) {
    final (g, out) = build(w, vf, bf);
    for (var s = 0; s < pairs.length; s += 64) {
      final batch =
          pairs.sublist(s, s + 64 > pairs.length ? pairs.length : s + 64);
      final got = runBatch(g, out, w, batch);
      for (var i = 0; i < batch.length; i++) {
        final (a, b) = batch[i];
        final want = reference(a, b, w);
        expect(got[i], equals(want), reason: '$name at width $w: a=$a b=$b');
        checked += 1;
      }
    }
  }
  return checked;
}

void main() {
  test('widths one to eight exhaustively', () {
    var checked = 0;
    for (var w = 1; w <= 8; w++) {
      final n = BigInt.one << w;
      final pairs = <(BigInt, BigInt)>[];
      for (var a = BigInt.zero; a < n; a += BigInt.one) {
        for (var b = BigInt.zero; b < n; b += BigInt.one) {
          pairs.add((a, b));
        }
      }
      checked += checkAll(w, pairs);
    }
    // 21 operations × Σ 4^w for w = 1..8.
    var sum = 0;
    for (var w = 1; w <= 8; w++) {
      var p = 1;
      for (var i = 0; i < w; i++) {
        p *= 4;
      }
      sum += p;
    }
    expect(checked, equals(21 * sum));
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('wide widths on random operands', () {
    final rng = Rng(0x0123456789ABCDEF);
    for (final w in [9, 12, 16, 17, 31, 32, 33, 48, 63, 64]) {
      final pairs = <(BigInt, BigInt)>[];
      for (var i = 0; i < 256; i++) {
        final a = rng.nextU128() & mask(w);
        // Small shift amounts and equal operands need to appear too.
        final BigInt b;
        switch (i % 4) {
          case 0:
            b = BigInt.from(u64mod(rng.next(), w + 2));
          case 1:
            b = a;
          default:
            b = rng.nextU128() & mask(w);
        }
        pairs.add((a, b));
      }
      checkAll(w, pairs);
    }
  }, timeout: const Timeout(Duration(minutes: 20)));
}
