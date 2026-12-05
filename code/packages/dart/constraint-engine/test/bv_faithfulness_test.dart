/// Is the `Predicate` -> circuit lowering faithful? (30 tests.)
///
/// The lowered AIG is simulated and compared against SMT-LIB
/// definitions written with plain integers; end-to-end checks go
/// through the tactic (Tseitin, CDCL, DRAT).
library;

import 'package:coding_adventures_bit_blaster/bit_blaster.dart' as bb;
import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart';
import 'package:coding_adventures_drat_check/drat_check.dart' as kernel;
import 'package:test/test.dart';

// ---------------------------------------------------------------------------
// Reference semantics
// ---------------------------------------------------------------------------

BigInt mask(int w) => w >= 128
    ? (BigInt.one << 128) - BigInt.one
    : (BigInt.one << w) - BigInt.one;

BigInt signed(BigInt x, int w) {
  if (((x >> (w - 1)) & BigInt.one) == BigInt.one) {
    return x - (BigInt.one << w);
  }
  return x;
}

BigInt wrap(BigInt x, int w) => x & mask(w);

BigInt shlRef(BigInt a, BigInt s, int w) =>
    s >= BigInt.from(w) ? BigInt.zero : (a << s.toInt()) & mask(w);

BigInt lshrRef(BigInt a, BigInt s, int w) =>
    s >= BigInt.from(w) ? BigInt.zero : a >> s.toInt();

BigInt ashrRef(BigInt a, BigInt s, int w) {
  // Arithmetic shift by 127 or more leaves only sign bits, which is
  // also what any shift by >= w does for a w-bit value (w <= 64
  // here).
  final k = s < BigInt.from(127) ? s.toInt() : 127;
  return wrap(signed(a, w) >> k, w);
}

BigInt udivRef(BigInt a, BigInt b, int w) =>
    b == BigInt.zero ? mask(w) : a ~/ b; // b = 0: all ones

BigInt uremRef(BigInt a, BigInt b) => b == BigInt.zero ? a : a.remainder(b);

BigInt sdivRef(BigInt a, BigInt b, int w) {
  final sa = signed(a, w), sb = signed(b, w);
  if (sb == BigInt.zero) {
    return sa < BigInt.zero ? BigInt.one : mask(w);
  }
  return wrap(sa ~/ sb, w); // Dart `~/` truncates toward zero
}

BigInt sremRef(BigInt a, BigInt b, int w) {
  final sa = signed(a, w), sb = signed(b, w);
  if (sb == BigInt.zero) {
    return a;
  }
  return wrap(sa.remainder(sb), w);
}

/// `a - b * floor(a / b)`: the remainder takes the sign of the
/// divisor.
BigInt smodRef(BigInt a, BigInt b, int w) {
  final sa = signed(a, w), sb = signed(b, w);
  if (sb == BigInt.zero) {
    return a;
  }
  final trunc = sa ~/ sb;
  final floor = sa.remainder(sb) != BigInt.zero &&
          ((sa < BigInt.zero) != (sb < BigInt.zero))
      ? trunc - BigInt.one
      : trunc;
  return wrap(sa - sb * floor, w);
}

// ---------------------------------------------------------------------------
// The catalogue of operations under test
// ---------------------------------------------------------------------------

core.Predicate v(String n) => core.PVar(n);

core.Predicate app(String f, List<core.Predicate> args) =>
    core.PApply(f: f, args: args);

/// `((_ name i…) operand)` in the tactic's flattened form.
core.Predicate idx(String name, List<BigInt> indices, core.Predicate operand) =>
    app('_', [v(name), for (final i in indices) core.PInt(i), operand]);

core.Predicate eq(core.Predicate a, core.Predicate b) => core.PEq(a, b);

core.Predicate neq(core.Predicate a, core.Predicate b) => core.PNEq(a, b);

/// `(_ bvN w)`.
core.Predicate lit(int w, BigInt value) =>
    app('_', [v('bv$value'), core.PInt(BigInt.from(w))]);

typedef BuildFn = core.Predicate Function(List<core.Predicate>);
typedef RefFn = BigInt Function(List<BigInt>);

/// One operation: how to build its `Predicate`, what it must
/// compute, and the shape of the result.
class Op {
  Op(
      {required this.name,
      required this.arity,
      required this.build,
      required this.reference,
      required this.outWidth});

  final String name;

  /// How many of the free variables `x`, `y`, `z` it reads.
  final int arity;
  final BuildFn build;

  /// Reference over the operand values.
  final RefFn reference;

  /// Result width in bits, or null for a Boolean.
  final int? outWidth;
}

typedef BinRef = BigInt Function(BigInt, BigInt, int);

BinRef foldRef(String name) {
  switch (name) {
    case 'bvadd':
      return (a, b, w) => (a + b) & mask(w);
    case 'bvsub':
      return (a, b, w) => (a - b) & mask(w);
    case 'bvmul':
      return (a, b, w) => (a * b) & mask(w);
    case 'bvand':
      return (a, b, _) => a & b;
    case 'bvor':
      return (a, b, _) => a | b;
    default:
      return (a, b, _) => a ^ b;
  }
}

/// Every operation the tactic lowers, instantiated at width [w].
List<Op> catalogue(int w) {
  final ops = <Op>[];
  final m = mask(w);

  ops.add(Op(
      name: 'bvnot',
      arity: 1,
      outWidth: w,
      build: (a) => app('bvnot', [a[0]]),
      reference: (v) => ~v[0] & m));
  ops.add(Op(
      name: 'bvneg',
      arity: 1,
      outWidth: w,
      build: (a) => app('bvneg', [a[0]]),
      reference: (v) => wrap(-v[0], w)));
  // Every extract slice.
  for (var hi = 0; hi < w; hi++) {
    for (var lo = 0; lo <= hi; lo++) {
      ops.add(Op(
          name: 'extract $hi $lo',
          arity: 1,
          outWidth: hi - lo + 1,
          build: (a) =>
              idx('extract', [BigInt.from(hi), BigInt.from(lo)], a[0]),
          reference: (v) => (v[0] >> lo) & mask(hi - lo + 1)));
    }
  }
  // Extensions by 0..=3, and by 9 (crosses a byte boundary).
  for (final k in [0, 1, 2, 3, 9]) {
    ops.add(Op(
        name: 'zero_extend $k',
        arity: 1,
        outWidth: w + k,
        build: (a) => idx('zero_extend', [BigInt.from(k)], a[0]),
        reference: (v) => v[0]));
    ops.add(Op(
        name: 'sign_extend $k',
        arity: 1,
        outWidth: w + k,
        build: (a) => idx('sign_extend', [BigInt.from(k)], a[0]),
        reference: (v) => wrap(signed(v[0], w), w + k)));
  }

  final binary = <(String, BinRef)>[
    ('bvand', foldRef('bvand')),
    ('bvor', foldRef('bvor')),
    ('bvxor', foldRef('bvxor')),
    ('bvadd', foldRef('bvadd')),
    ('bvsub', foldRef('bvsub')),
    ('bvmul', foldRef('bvmul')),
    ('bvshl', shlRef),
    ('bvlshr', lshrRef),
    ('bvashr', ashrRef),
    ('bvudiv', udivRef),
    ('bvurem', (a, b, _) => uremRef(a, b)),
    ('bvsdiv', sdivRef),
    ('bvsrem', sremRef),
    ('bvsmod', smodRef),
  ];
  for (final (name, f) in binary) {
    ops.add(Op(
        name: name,
        arity: 2,
        outWidth: w,
        build: (a) => app(name, [a[0], a[1]]),
        reference: (v) => f(v[0], v[1], w)));
  }

  final cmps = <(String, bool Function(BigInt, BigInt, int))>[
    ('bvult', (a, b, _) => a < b),
    ('bvule', (a, b, _) => a <= b),
    ('bvugt', (a, b, _) => a > b),
    ('bvuge', (a, b, _) => a >= b),
    ('bvslt', (a, b, w) => signed(a, w) < signed(b, w)),
    ('bvsle', (a, b, w) => signed(a, w) <= signed(b, w)),
    ('bvsgt', (a, b, w) => signed(a, w) > signed(b, w)),
    ('bvsge', (a, b, w) => signed(a, w) >= signed(b, w)),
  ];
  for (final (name, f) in cmps) {
    ops.add(Op(
        name: name,
        arity: 2,
        outWidth: null,
        build: (a) => app(name, [a[0], a[1]]),
        reference: (v) => f(v[0], v[1], w) ? BigInt.one : BigInt.zero));
  }
  ops.add(Op(
      name: '=',
      arity: 2,
      outWidth: null,
      build: (a) => eq(a[0], a[1]),
      reference: (v) => v[0] == v[1] ? BigInt.one : BigInt.zero));
  ops.add(Op(
      name: 'distinct',
      arity: 2,
      outWidth: null,
      build: (a) => neq(a[0], a[1]),
      reference: (v) => v[0] != v[1] ? BigInt.one : BigInt.zero));

  ops.add(Op(
      name: 'concat x y',
      arity: 2,
      outWidth: 2 * w,
      build: (a) => app('concat', [a[0], a[1]]),
      reference: (v) => (v[0] << w) | v[1]));
  if (w >= 2) {
    // Unequal widths: (extract w-1 1 x) ++ y has width (w-1) + w.
    ops.add(Op(
        name: 'concat (extract x) y',
        arity: 2,
        outWidth: 2 * w - 1,
        build: (a) => app('concat', [
              idx('extract', [BigInt.from(w - 1), BigInt.one], a[0]),
              a[1]
            ]),
        reference: (v) => ((v[0] >> 1) << w) | v[1]));
  }

  // Left-associative n-ary folding, and ite.
  for (final name in ['bvadd', 'bvsub', 'bvmul', 'bvand', 'bvor', 'bvxor']) {
    final f = foldRef(name);
    ops.add(Op(
        name: '$name x y z',
        arity: 3,
        outWidth: w,
        build: (a) => app(name, [a[0], a[1], a[2]]),
        reference: (v) => f(f(v[0], v[1], w), v[2], w)));
  }
  ops.add(Op(
      name: 'ite (bvult x y) x z',
      arity: 3,
      outWidth: w,
      build: (a) => core.PIte(app('bvult', [a[0], a[1]]), a[0], a[2]),
      reference: (v) => v[0] < v[1] ? v[0] : v[2]));
  ops.add(Op(
      name: 'ite (= x y) (bvnot z) z',
      arity: 3,
      outWidth: w,
      build: (a) => core.PIte(eq(a[0], a[1]), app('bvnot', [a[2]]), a[2]),
      reference: (v) => v[0] == v[1] ? ~v[2] & m : v[2]));
  return ops;
}

// ---------------------------------------------------------------------------
// Check 1: simulate the lowered AIG
// ---------------------------------------------------------------------------

const _vars = ['x', 'y', 'z'];

core.SortEnv envOf(int arity, int w) => {
      for (var i = 0; i < arity; i++) _vars[i]: core.SortBitVec(w),
    };

/// Lower [spec] over [arity] variables of width [w].
(Lowering, Term, List<List<int>>) lowerOp(Op spec, int w) {
  Lowering l;
  try {
    l = Lowering(envOf(spec.arity, w));
  } catch (e) {
    throw StateError('declarations lower: $e');
  }
  final args = [for (var i = 0; i < spec.arity; i++) v(_vars[i])];
  Term term;
  try {
    term = l.term(spec.build(args));
  } catch (e) {
    throw StateError('${spec.name} at width $w: $e');
  }
  final inputs = <List<int>>[];
  for (var k = 0; k < spec.arity; k++) {
    final t = l.vars[l.index[_vars[k]]!].$2;
    if (t is! TermBv) {
      throw StateError('unreachable');
    }
    inputs.add([
      for (final e in t.bits.bits)
        switch (l.aig.node(e.node())) {
          bb.NodeInput(:final index) => index,
          _ => throw StateError('unreachable'),
        }
    ]);
  }
  return (l, term, inputs);
}

/// Check [spec] on the given assignments, 64 at a time. Returns how
/// many.
int simulateOp(Op spec, int w, Iterator<List<BigInt>> assignments) {
  final (l, term, inputs) = lowerOp(spec, w);
  final List<bb.Edge> out;
  if (term is TermBool) {
    out = [term.edge];
  } else if (term is TermBv) {
    out = List.of(term.bits.bits);
  } else {
    throw StateError('unreachable');
  }
  expect(out.length, equals(spec.outWidth ?? 1),
      reason: '${spec.name} at width $w: result width');
  var count = 0;
  while (true) {
    final batch = <List<BigInt>>[];
    for (var i = 0; i < 64; i++) {
      if (!assignments.moveNext()) {
        break;
      }
      batch.add(assignments.current);
    }
    if (batch.isEmpty) {
      return count;
    }
    final words = List<int>.filled(l.aig.numInputs(), 0);
    for (var j = 0; j < batch.length; j++) {
      final vals = batch[j];
      for (var k = 0; k < inputs.length; k++) {
        final ins = inputs[k];
        for (var bit = 0; bit < ins.length; bit++) {
          if (((vals[k] >> bit) & BigInt.one) == BigInt.one) {
            words[ins[bit]] |= 1 << j;
          }
        }
      }
    }
    final values = l.aig.simulate(words);
    for (var j = 0; j < batch.length; j++) {
      final vals = batch[j];
      var got = BigInt.zero;
      for (var i = 0; i < out.length; i++) {
        if ((bb.edgeValue(values, out[i]) >> j & 1) == 1) {
          got += BigInt.one << i;
        }
      }
      final want = spec.reference(vals.sublist(0, spec.arity));
      expect(got, equals(want),
          reason: '${spec.name} at width $w on '
              '${vals.sublist(0, spec.arity)}: lowered 0x${got.toRadixString(16)}, '
              'reference 0x${want.toRadixString(16)}');
      count += 1;
    }
  }
}

/// All assignments of [arity] variables of width [w].
Iterable<List<BigInt>> everyAssignment(int w, int arity) sync* {
  final n = BigInt.one << (w * arity);
  for (var p = BigInt.zero; p < n; p += BigInt.one) {
    final v = [BigInt.zero, BigInt.zero, BigInt.zero];
    var rest = p;
    for (var k = 0; k < arity; k++) {
      v[k] = rest & mask(w);
      rest >>= w;
    }
    yield v;
  }
}

/// Deterministic xorshift64*.
class _Rng {
  _Rng(this.state);

  int state;

  int next() {
    state ^= state >>> 12;
    state ^= state << 25;
    state ^= state >>> 27;
    state = state * 0x2545F4914F6CDD1D;
    return state;
  }
}

/// Corner values of width [w].
List<BigInt> corners(int w) {
  final m = mask(w);
  final half = BigInt.one << (w - 1);
  final v = [
    BigInt.zero,
    BigInt.one,
    BigInt.two,
    m,
    m - BigInt.one,
    half,
    half - BigInt.one,
    half + BigInt.one,
    BigInt.from(w) - BigInt.one,
    BigInt.from(w),
    BigInt.from(w) + BigInt.one,
  ];
  final masked = [for (final x in v) x & m];
  masked.sort();
  return masked.toSet().toList();
}

/// Every pair of corners, then [count] seeded random assignments.
List<List<BigInt>> randomAssignments(int w, int arity, int count, int seed) {
  final rng = _Rng(seed);
  final c = corners(w);
  final out = <List<BigInt>>[];
  for (final a in c) {
    for (final b in c) {
      out.add([
        a,
        b,
        c[_u64mod(rng.next(), c.length)],
      ]);
    }
  }
  for (var i = 0; i < count; i++) {
    final v = [BigInt.zero, BigInt.zero, BigInt.zero];
    for (var k = 0; k < arity; k++) {
      final r = (BigInt.from(rng.next()).toUnsigned(64) << 64) |
          BigInt.from(rng.next()).toUnsigned(64);
      v[k] = r & mask(w);
    }
    out.add(v);
  }
  return out;
}

int _u64mod(int state, int n) {
  if (state >= 0) {
    return state % n;
  }
  final p32 = (1 << 32) % n;
  return ((p32 * p32) % n + state) % n;
}

void main() {
  test('widths 1 to 8 unary and binary exhaustive', () {
    var total = 0;
    for (var w = 1; w <= 8; w++) {
      for (final spec in catalogue(w).where((s) => s.arity <= 2)) {
        total += simulateOp(spec, w, everyAssignment(w, spec.arity).iterator);
      }
    }
    expect(total > 2000000, isTrue, reason: 'only $total checks ran');
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('widths 1 to 4 ternary exhaustive', () {
    for (var w = 1; w <= 4; w++) {
      for (final spec in catalogue(w).where((s) => s.arity == 3)) {
        simulateOp(spec, w, everyAssignment(w, 3).iterator);
      }
    }
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('widths 5 to 8 ternary sampled', () {
    for (var w = 5; w <= 8; w++) {
      for (final spec in catalogue(w).where((s) => s.arity == 3)) {
        simulateOp(
            spec, w, randomAssignments(w, 3, 5000, 0xA11CE ^ w).iterator);
      }
    }
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('widths 16 32 64 random and corners', () {
    for (final w in [16, 32, 64]) {
      for (final spec
          in catalogue(w).where((s) => _wideExtractIsChecked(s.name, w))) {
        simulateOp(spec, w,
            randomAssignments(w, spec.arity, 4000, 0xBEEF0000 + w).iterator);
      }
    }
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('wide vectors beyond u128 wire correctly', () {
    // 200 bits is past the u128 reference, so check the wiring
    // structurally.
    const w = 200;
    final env = {'x': const core.SortBitVec(w)};
    final l = Lowering(env);
    // (concat ((_ extract 99 0) x) ((_ extract 199 100) x)) swaps
    // the halves.
    final swapped = app('concat', [
      idx('extract', [BigInt.from(99), BigInt.zero], v('x')),
      idx('extract', [BigInt.from(199), BigInt.from(100)], v('x')),
    ]);
    final tb = l.term(swapped);
    if (tb is! TermBv) {
      fail('expected a bit-vector');
    }
    final tx = l.vars[0].$2;
    if (tx is! TermBv) {
      fail('expected a bit-vector');
    }
    final b = tb.bits, x = tx.bits;
    expect(b.width(), equals(200));
    for (var i = 0; i < 100; i++) {
      expect(b.bits[i], equals(x.bits[100 + i]),
          reason: 'low half of the result is x\'s high half');
      expect(b.bits[100 + i], equals(x.bits[i]),
          reason: 'high half of the result is x\'s low half');
    }
    final ts = l.term(idx('sign_extend', [BigInt.from(28)], v('x')));
    if (ts is! TermBv) {
      fail('expected a bit-vector');
    }
    final s = ts.bits;
    expect(s.width(), equals(228));
    expect(s.bits.sublist(200).every((e) => e == x.bits[199]), isTrue);
    final tz = l.term(idx('zero_extend', [BigInt.from(28)], v('x')));
    if (tz is! TermBv) {
      fail('expected a bit-vector');
    }
    final z = tz.bits;
    expect(z.bits.sublist(200).every((e) => e == bb.Edge.False), isTrue);
  });

  test('division by zero follows smt lib', () {
    for (final w in [1, 4, 8, 16]) {
      final m = mask(w);
      final half = BigInt.one << (w - 1);
      for (final a in [BigInt.zero, BigInt.one, m, half]) {
        _pinned(w, 'bvudiv', a, BigInt.zero, m); // x / 0 = all ones
        _pinned(w, 'bvurem', a, BigInt.zero, a); // x mod 0 = x
        _pinned(w, 'bvsrem', a, BigInt.zero, a);
        _pinned(w, 'bvsmod', a, BigInt.zero, a);
        // bvsdiv x 0 = -1 for x >= 0, +1 for x < 0.
        _pinned(w, 'bvsdiv', a, BigInt.zero,
            ((a >> (w - 1)) & BigInt.one) == BigInt.zero ? m : BigInt.one);
      }
    }
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('signed overflow wraps', () {
    for (final w in [2, 4, 8, 16]) {
      final m = mask(w);
      final min = BigInt.one << (w - 1);
      _pinned(w, 'bvsdiv', min, m, min); // MIN / -1 = MIN
      _pinned(w, 'bvsrem', min, m, BigInt.zero); // MIN rem -1 = 0
      _pinned(w, 'bvsmod', min, m, BigInt.zero);
    }
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('smod srem sdiv known values', () {
    const w = 4;
    BigInt v(int x) => wrap(BigInt.from(x), w);
    for (final (a, b, sdiv, srem, smod) in [
      (7, 3, 2, 1, 1),
      (-7, 3, -2, -1, 2),
      (7, -3, -2, 1, -2),
      (-7, -3, 2, -1, -1),
      (-8, -1, -8, 0, 0),
      (5, 0, -1, 5, 5),
      (-5, 0, 1, -5, -5),
    ]) {
      _pinned(w, 'bvsdiv', v(a), v(b), v(sdiv));
      _pinned(w, 'bvsrem', v(a), v(b), v(srem));
      _pinned(w, 'bvsmod', v(a), v(b), v(smod));
    }
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('end to end widths 1 to 3 exhaustive', () {
    for (var w = 1; w <= 3; w++) {
      for (final spec in catalogue(w).where((s) => s.arity <= 2)) {
        final all = everyAssignment(w, spec.arity).toList();
        _checkEndToEnd(spec, w, all);
      }
    }
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('end to end width 3 ternary exhaustive', () {
    for (final spec in catalogue(3).where((s) => s.arity == 3)) {
      final all = everyAssignment(3, 3).toList();
      _checkEndToEnd(spec, 3, all);
    }
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('end to end widths 4 and 16 sampled', () {
    for (final w in [4, 16]) {
      for (final spec in catalogue(w).where((s) =>
          _wideExtractIsChecked(s.name, w) &&
          (w == 4 || !s.name.startsWith('extract')))) {
        final List<List<BigInt>> sample;
        if (w == 4) {
          final all = everyAssignment(w, spec.arity).toList();
          sample = [for (var i = 0; i < all.length; i += 37) all[i]];
        } else {
          final all = randomAssignments(w, spec.arity, 8, 0xE2E ^ w);
          sample = [for (var i = 0; i < all.length; i += 23) all[i]];
        }
        _checkEndToEnd(spec, w, sample);
      }
    }
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('malformed new forms are unknown', () {
    final e = {
      'x': const core.SortBitVec(8),
      'y': const core.SortBitVec(4),
    };
    String unknown(core.Predicate t) {
      final r = BvTactic.solve([eq(t, t)], e);
      if (r is Unknown) {
        return r.reason;
      }
      fail('expected Unknown, got $r');
    }

    expect(unknown(idx('extract', [BigInt.from(8), BigInt.zero], v('x'))),
        contains('needs lo <= hi < width'));
    expect(unknown(idx('extract', [BigInt.from(2), BigInt.from(3)], v('x'))),
        contains('needs lo <= hi < width'));
    expect(unknown(idx('extract', [BigInt.from(-1), BigInt.zero], v('x'))),
        contains('non-negative'));
    expect(unknown(idx('zero_extend', [BigInt.from(-1)], v('x'))),
        contains('non-negative'));
    expect(unknown(idx('zero_extend', [BigInt.from(505)], v('x'))),
        contains('width 513'));
    expect(
        unknown(idx('sign_extend', [(BigInt.one << 127) - BigInt.one], v('x'))),
        contains('bit-vector width'));
    expect(unknown(idx('rotate_left', [BigInt.one], v('x'))),
        contains('indexed term'));
    expect(
        unknown(app('_', [core.PInt(BigInt.one)])), contains('indexed term'));
    expect(
        unknown(app('bvudiv', [v('x'), v('y')])), contains('widths 8 and 4'));
    expect(unknown(app('bvsmod', [v('x')])), contains('takes 2 arguments'));
    expect(unknown(app('concat', [v('x')])), contains('takes 2 arguments'));
    expect(unknown(app('concat', [v('x'), core.PBool(true)])),
        contains('Boolean where'));
    // Concatenation may not exceed the width limit.
    final big = {
      'a': const core.SortBitVec(300),
      'b': const core.SortBitVec(300),
    };
    final c = app('concat', [v('a'), v('b')]);
    final r = BvTactic.solve([eq(c, c)], big);
    expect(r is Unknown && r.reason.contains('width 600'), isTrue);
  });

  test('wide division is refused before it is built', () {
    // A 512-bit divider would first build millions of gates; the
    // estimate refuses it up front.
    final e = envOf(2, 512);
    for (final f in ['bvudiv', 'bvurem', 'bvsdiv', 'bvsrem', 'bvsmod']) {
      final p = eq(app(f, [v('x'), v('y')]), v('x'));
      final sw = Stopwatch()..start();
      final r = BvTactic.solve([p], e);
      expect(r is Unknown && r.reason.contains('MAX_AIG_NODES'), isTrue,
          reason: f);
      expect(sw.elapsed.inSeconds < 5, isTrue, reason: '$f refused slowly');
    }
  });

  test('division cost estimate is conservative', () {
    // The pre-check estimate must be at least the real gate count.
    for (final w in [1, 2, 8, 33, 64, 100]) {
      for (final f in ['bvudiv', 'bvurem', 'bvsdiv', 'bvsrem', 'bvsmod']) {
        final l = Lowering(envOf(2, w));
        final before = l.aig.numNodes();
        try {
          l.term(app(f, [v('x'), v('y')]));
        } catch (e) {
          fail('$f $w: $e');
        }
        final used = l.aig.numNodes() - before;
        expect(used <= divisionGateEstimate(w), isTrue,
            reason: '$f at $w: $used gates > estimate');
      }
    }
  });

  test('multiplication cost estimate is conservative', () {
    // The pre-check estimate must be at least the real gate count,
    // and not so loose that it refuses sizes the real circuit would
    // fit.
    for (final w in [
      1,
      2,
      3,
      4,
      5,
      7,
      8,
      9,
      13,
      16,
      17,
      31,
      32,
      33,
      47,
      63,
      64,
      65,
      100,
      127,
      128,
      200
    ]) {
      final l = Lowering(envOf(2, w));
      final before = l.aig.numNodes();
      final callsBefore = l.aig.numAndCalls();
      try {
        l.term(app('bvmul', [v('x'), v('y')]));
      } catch (e) {
        fail('bvmul $w: $e');
      }
      final used = l.aig.numNodes() - before;
      final est = multiplicationGateEstimate(w);
      expect(used <= est, isTrue,
          reason: 'bvmul at $w: $used gates > estimate $est');
      final calls = l.aig.numAndCalls() - callsBefore;
      final callEst = multiplicationAndCallEstimate(w);
      expect(calls <= callEst, isTrue,
          reason: 'bvmul at $w: $calls gate calls > estimate $callEst');
      if (w >= 16) {
        expect(est <= 4 * used, isTrue,
            reason:
                'bvmul at $w: estimate $est is more than 4x the real $used');
      }
    }
  });

  test('wide multiplication is refused before it is built', () {
    // The smallest width whose estimate no longer fits under the
    // node cap is refused without building anything; one below it
    // still goes through.
    var over = -1;
    for (var w = 1; w <= maxBvWidth; w++) {
      if (multiplicationGateEstimate(w) > maxAigNodes) {
        over = w;
        break;
      }
    }
    for (final w in [over, 512]) {
      final l = Lowering(envOf(2, w));
      final before = l.aig.numNodes();
      Object? r;
      try {
        r = l.term(app('bvmul', [v('x'), v('y')]));
      } catch (e) {
        r = e;
      }
      expect('$r'.contains('MAX_AIG_NODES'), isTrue, reason: 'bvmul at $w: $r');
      expect(l.aig.numNodes(), equals(before),
          reason: 'bvmul at $w built gates before refusing');
      expect(l.aig.numAndCalls(), equals(0),
          reason: 'bvmul at $w did work before refusing');
      final p = eq(app('bvmul', [x(), y()]), x());
      final s = BvTactic.solve([p], envOf(2, w));
      expect(s is Unknown && s.reason.contains('MAX_AIG_NODES'), isTrue);
    }
    final l = Lowering(envOf(2, over - 1));
    l.term(app('bvmul', [v('x'), v('y')])); // must not throw
    // (No wall-clock assertion: the unchanged node and gate-call
    // counts above already prove nothing was built, and timing is
    // flaky on loaded CI.)
  });

  test('a long bvmul chain is refused mid fold before the overflowing step',
      () {
    // n-ary `bvmul` multiplies left to right and reserves before each
    // step. At 128 bits one product is ~65k nodes, so a chain of
    // distinct operands (x·y·z·…, each product a new circuit) crosses
    // the node cap within a few steps; the refusal comes before the
    // step that would cross it.
    const w = 128;
    final names = [for (var i = 0; i < 8; i++) 'v$i'];
    final env = {
      for (final n in names) n: const core.SortBitVec(w),
    };
    final distinct = [for (final n in names) v(n)];
    final l = Lowering(env);
    Object? r;
    try {
      r = l.term(app('bvmul', distinct));
    } catch (e) {
      r = e;
    }
    expect('$r'.contains('MAX_AIG_NODES'), isTrue,
        reason: 'distinct chain: $r');
    expect(l.aig.numNodes() <= maxAigNodes, isTrue,
        reason: 'node cap crossed before refusal');
  });

  test(
      'repeated identical multipliers are refused on work before crossing the cap',
      () {
    // `(bvadd m m m …)` with `m = (bvmul v0 v1)`: structural hashing
    // makes every copy after the first free in NODES, so the node
    // reservation never trips, but each copy repeats ~10 w² gate
    // constructions. The work reservation must refuse before the step
    // that would pass MAX_GATE_CALLS; a check made only after
    // building would overshoot by one multiplier.
    const w = 128;
    final env = {
      'v0': const core.SortBitVec(w),
      'v1': const core.SortBitVec(w),
    };
    final m = app('bvmul', [v('v0'), v('v1')]);
    final copies = List.filled(40, m);
    final l = Lowering(env);
    Object? r;
    try {
      r = l.term(app('bvadd', copies));
    } catch (e) {
      r = e;
    }
    expect('$r'.contains('MAX_GATE_CALLS'), isTrue,
        reason: 'repeated multipliers: $r');
    expect(l.aig.numAndCalls() <= maxGateCalls, isTrue,
        reason: 'work cap crossed before refusal');
    expect(l.aig.numNodes() < maxAigNodes ~/ 2, isTrue,
        reason: 'copies should have been structurally shared');
  });

  test('wide identities without a multiplier are certified', () {
    for (final w in [16, 32, 64]) {
      final e = envOf(2, w);
      final zero = lit(w, BigInt.zero);
      final one = lit(w, BigInt.one);
      final top = BigInt.from(w - 1);
      _proved(
          e, 'a+b = b+a', app('bvadd', [x(), y()]), app('bvadd', [y(), x()]));
      _proved(
          e,
          'a-b = a+(-b)',
          app('bvsub', [x(), y()]),
          app('bvadd', [
            x(),
            app('bvneg', [y()])
          ]));
      _proved(
          e,
          '-a = ~a + 1',
          app('bvneg', [x()]),
          app('bvadd', [
            app('bvnot', [x()]),
            one
          ]));
      _proved(
          e,
          'a xor b = (a|b) & ~(a&b)',
          app('bvxor', [x(), y()]),
          app('bvand', [
            app('bvor', [x(), y()]),
            app('bvnot', [
              app('bvand', [x(), y()])
            ])
          ]));
      _proved(
          e,
          'a + ~a = -1',
          app('bvadd', [
            x(),
            app('bvnot', [x()])
          ]),
          app('bvnot', [zero]));
      _proved(e, 'a < b <=> not (b <= a)', core.PNot(app('bvult', [x(), y()])),
          app('bvule', [y(), x()]));
      _proved(e, 'signed negative <=> top bit', app('bvslt', [x(), zero]),
          eq(idx('extract', [top, top], x()), lit(1, BigInt.one)));
      _proved(
          e,
          'concat/extract round trip',
          x(),
          app('concat', [
            idx('extract', [top, BigInt.from(w) ~/ BigInt.two], x()),
            idx('extract',
                [BigInt.from(w) ~/ BigInt.two - BigInt.one, BigInt.zero], x()),
          ]));
      // Division by zero is part of the definition, so it can be
      // proved.
      _proved(
          e, 'x udiv 0 = -1', app('bvudiv', [x(), zero]), app('bvnot', [zero]));
      _proved(e, 'x urem 0 = x', app('bvurem', [x(), zero]), x());
      _proved(e, 'x smod 0 = x', app('bvsmod', [x(), zero]), x());
      _proved(e, 'x srem 1 = 0', app('bvsrem', [x(), one]), zero);
      _proved(e, 'x udiv 1 = x', app('bvudiv', [x(), one]), x());
      _proved(e, 'x sdiv 1 = x', app('bvsdiv', [x(), one]), x());
    }
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('wide multiplication by constants is certified', () {
    for (final w in [16, 32, 64]) {
      final e = envOf(2, w);
      core.Predicate shl(BigInt k) => app('bvshl', [x(), lit(w, k)]);
      _proved(e, 'x*0', app('bvmul', [x(), lit(w, BigInt.zero)]),
          lit(w, BigInt.zero));
      _proved(e, 'x*1', app('bvmul', [x(), lit(w, BigInt.one)]), x());
      _proved(
          e, 'x*2', app('bvmul', [x(), lit(w, BigInt.two)]), shl(BigInt.one));
      _proved(e, 'x*3', app('bvmul', [x(), lit(w, BigInt.from(3))]),
          app('bvadd', [x(), shl(BigInt.one)]));
      _proved(e, 'x*5', app('bvmul', [x(), lit(w, BigInt.from(5))]),
          app('bvadd', [x(), shl(BigInt.two)]));
      _proved(e, 'x*7', app('bvmul', [x(), lit(w, BigInt.from(7))]),
          app('bvsub', [shl(BigInt.from(3)), x()]));
      _proved(
          e,
          'x*2^(w-1)',
          app('bvmul', [x(), lit(w, BigInt.one << (w - 1))]),
          shl(BigInt.from(w - 1)));
      _proved(
          e,
          '2^(w/2) * 2^(w/2) = 0',
          app('bvmul',
              [lit(w, BigInt.one << (w ~/ 2)), lit(w, BigInt.one << (w ~/ 2))]),
          lit(w, BigInt.zero));
    }
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('multiplier low halves decompose', () {
    for (final (w, h) in [(16, 8), (32, 16), (64, 32), (32, 8), (64, 8)]) {
      final e = envOf(2, w);
      core.Predicate low(core.Predicate p) =>
          idx('extract', [BigInt.from(h - 1), BigInt.zero], p);
      _proved(e, 'low $h bits of the $w-bit product',
          low(app('bvmul', [x(), y()])), app('bvmul', [low(x()), low(y())]));
    }
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('a work budget too small gives unknown never unsat', () {
    final (e, p) = _negOneMiter(8);
    expect(
        _solveWithBudget([p], e, kernel.defaultMaxWork), equals(const Unsat()));
    final r = _solveWithBudget([p], e, 1 << 10);
    if (r is Unknown) {
      expect(r.reason.contains('work budget exhausted'), isTrue,
          reason: r.reason);
    } else {
      fail('a proof the kernel could not finish must be Unknown, got $r');
    }
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('multiplier by minus one certified up to twelve bits', () {
    for (final w in [9, 10, 12]) {
      final (e, p) = _negOneMiter(w);
      expect(BvTactic.solve([p], e), equals(const Unsat()), reason: 'w=$w');
    }
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('multiplier by minus one at sixteen bits needs a larger work budget',
      () {
    final (e, p) = _negOneMiter(16);
    final r = BvTactic.solve([p], e);
    if (r is Unknown) {
      expect(r.reason.contains('work budget exhausted'), isTrue,
          reason: r.reason);
    } else {
      fail('expected the default limit to refuse, got $r');
    }
    expect(_solveWithBudget([p], e, kernel.defaultMaxWork << 2),
        equals(const Unsat()));
  },
      skip: 'slow: runs in the BUILD file under --release --ignored',
      timeout: const Timeout(Duration(minutes: 120)));

  test('multiplier commutes certified up to seven bits', () {
    for (var w = 1; w <= 7; w++) {
      final e = envOf(2, w);
      _proved(
          e, 'a*b = b*a', app('bvmul', [x(), y()]), app('bvmul', [y(), x()]));
    }
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('boolean connectives match truth tables', () {
    final a = v('a'), b = v('b'), c = v('c');
    for (var bits = 0; bits < 8; bits++) {
      final va = bits & 1 == 1, vb = bits & 2 == 2, vc = bits & 4 == 4;
      void check(String name, core.Predicate p, bool want) =>
          expect(_boolTerm(p, va, vb, vc), equals(want),
              reason: '$name on $va $vb $vc');
      check('not', core.PNot(a), !va);
      check('and', core.PAnd([a, b, c]), va && vb && vc);
      check('or', core.POr([a, b, c]), va || vb || vc);
      check('and []', core.PAnd([]), true);
      check('or []', core.POr([]), false);
      check('implies', core.PImplies(a, b), !va || vb);
      check('iff', core.PIff(a, b), va == vb);
      check('= on Bool', eq(a, b), va == vb);
      check('distinct on Bool', neq(a, b), va != vb);
      check('ite on Bool', core.PIte(a, b, c), va ? vb : vc);
      check('true', const core.PBool(true), true);
      check('false', const core.PBool(false), false);
    }
  });

  test('ill formed terms are refused with a reason', () {
    final e = envOf(2, 4);
    String unknown(core.Predicate p) {
      final r = BvTactic.solve([p], e);
      if (r is Unknown) {
        return r.reason;
      }
      fail('expected Unknown, got $r');
    }

    final u = x(), vv = y();
    expect(unknown(eq(app('bvnot', [u, vv]), u)), contains('takes 1 argument'));
    expect(unknown(eq(app('bvneg', []), u)), contains('takes 1 argument'));
    for (final f in ['bvadd', 'bvand', 'bvor', 'bvxor', 'bvsub', 'bvmul']) {
      expect(unknown(eq(app(f, [u]), u)), contains('at least 2 arguments'),
          reason: f);
      final wide = idx('zero_extend', [BigInt.one], u);
      expect(
          unknown(eq(app(f, [u, vv, wide]), u)), contains('on widths 4 and 5'),
          reason: f);
    }
    for (final f in [
      'bvshl',
      'bvlshr',
      'bvashr',
      'bvult',
      'bvule',
      'bvugt',
      'bvuge',
      'bvslt',
      'bvsle',
      'bvsgt',
      'bvsge'
    ]) {
      expect(unknown(app(f, [u])), contains('takes 2 arguments'), reason: f);
      expect(
          unknown(app(f, [
            u,
            idx('zero_extend', [BigInt.one], vv)
          ])),
          contains('widths 4 and 5'),
          reason: f);
    }
    expect(unknown(eq(app('bvfoo', [u, vv]), u)),
        contains('`bvfoo` is not supported'));
    expect(unknown(eq(app('bvrotl', [u]), u)), contains('not supported'));
    // Mixed sorts and widths in `=`, `ite`, and Boolean/bit-vector
    // confusion.
    expect(unknown(eq(u, const core.PBool(true))),
        contains('different sorts or widths'));
    expect(unknown(eq(u, idx('zero_extend', [BigInt.one], vv))),
        contains('different sorts or widths'));
    core.Predicate ite(core.Predicate c, core.Predicate t, core.Predicate f) =>
        core.PIte(c, t, f);
    expect(
        unknown(eq(ite(const core.PBool(true), u, const core.PBool(false)), u)),
        contains('`ite` arms'));
    expect(
        unknown(eq(
            ite(const core.PBool(true), u,
                idx('zero_extend', [BigInt.one], vv)),
            u)),
        contains('`ite` arms'));
    expect(
        unknown(eq(ite(u, u, vv), u)), contains('bit-vector where a Boolean'));
    expect(unknown(core.PAnd([u])), contains('bit-vector where a Boolean'));
    expect(unknown(eq(app('bvnot', [const core.PBool(true)]), u)),
        contains('Boolean where a bit-vector'));
    expect(unknown(eq(v('nope'), u)), contains('undeclared `nope`'));
  });

  test('a cnf beyond the kernels variable limit is refused before solving', () {
    final l = Lowering({});
    var acc = bb.Edge.True;
    for (var i = 0; i < kernel.defaultMaxVars ~/ 2 + 1; i++) {
      final input = l.aig.input();
      acc = l.aig.and(acc, input);
    }
    final r = l.decide([acc], const kernel.Limits());
    if (r is Unknown) {
      expect(r.reason.contains("above drat-check's limit"), isTrue,
          reason: r.reason);
    } else {
      fail('expected Unknown, got $r');
    }
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('every small literal reads back', () {
    final l = Lowering({});
    (int, BigInt) valueOf(core.Predicate p) {
      final t = l.term(p);
      if (t is! TermBv) {
        fail('expected a bit-vector');
      }
      return (t.bits.width(), _constantValue(t.bits));
    }

    for (var w = 1; w <= 8; w++) {
      for (var vv = BigInt.zero; vv < (BigInt.one << w); vv += BigInt.one) {
        final bin = '#b${vv.toRadixString(2).padLeft(w, '0')}';
        expect(valueOf(v(bin)), equals((w, vv)), reason: bin);
        expect(valueOf(lit(w, vv)), equals((w, vv)), reason: '(_ bv$vv $w)');
      }
    }
    for (var digits = 1; digits <= 2; digits++) {
      for (var vv = BigInt.zero;
          vv < (BigInt.one << (4 * digits));
          vv += BigInt.one) {
        final hex = '#x${vv.toRadixString(16).padLeft(digits, '0')}';
        expect(valueOf(v(hex)), equals((4 * digits, vv)), reason: hex);
        // Upper-case digits are legal SMT-LIB hex.
        final upper =
            '#x${vv.toRadixString(16).padLeft(digits, '0').toUpperCase()}';
        expect(valueOf(v(upper)), equals((4 * digits, vv)), reason: upper);
      }
    }
    // The u128 boundary: a 128-bit constant of all ones, and 64-bit
    // corners.
    final u128max = (BigInt.one << 128) - BigInt.one;
    final u64max = (BigInt.one << 64) - BigInt.one;
    expect(valueOf(lit(128, u128max)), equals((128, u128max)));
    expect(valueOf(lit(127, mask(127))), equals((127, mask(127))));
    expect(valueOf(lit(64, u64max)), equals((64, u64max)));
    expect(valueOf(v('#x${'f' * 32}')), equals((128, u128max)));
    // Above 128 bits the high bits of a decimal constant are zero.
    expect(valueOf(lit(200, BigInt.from(5))), equals((200, BigInt.from(5))));
  });

  test('a literal one bit too wide is refused', () {
    final e = <String, core.Sort>{};
    for (final p in [
      lit(4, BigInt.from(16)),
      lit(1, BigInt.two),
      lit(127, BigInt.one << 127)
    ]) {
      final q = eq(p, p);
      final r = BvTactic.solve([q], e);
      expect(r is Unknown && r.reason.contains('does not fit'), isTrue);
    }
  });
}

/// At 32/64 bits every extract slice is wiring only; check the
/// boundary slices (full, top bit, low bit, byte-crossing ones).
bool _wideExtractIsChecked(String name, int w) {
  if (!name.startsWith('extract ')) {
    return true;
  }
  final parts = name.substring('extract '.length).split(' ');
  final hi = int.parse(parts[0]);
  final lo = int.parse(parts[1]);
  return w == 16 ||
      hi == w - 1 ||
      lo == 0 ||
      hi == lo ||
      (hi % 8 == 7 && lo % 8 == 0);
}

/// With the inputs pinned, `f(x, y) = want` must be SAT and `!=
/// want` UNSAT.
void _pinned(int w, String f, BigInt a, BigInt b, BigInt want) {
  final e = envOf(2, w);
  final pins = [eq(v('x'), lit(w, a)), eq(v('y'), lit(w, b))];
  final r = app(f, [v('x'), v('y')]);
  final yes = [...pins, eq(r, lit(w, want))];
  expect(BvTactic.solve(yes, e).model(), isNotNull,
      reason: '$f $a $b should be $want');
  final no = [...pins, neq(r, lit(w, want))];
  expect(BvTactic.solve(no, e), equals(const Unsat()),
      reason: '$f $a $b is not uniquely $want');
}

void _checkEndToEnd(Op spec, int w, List<List<BigInt>> assignments) {
  final e = envOf(spec.arity, w);
  final args = [for (var i = 0; i < spec.arity; i++) v(_vars[i])];
  final term = spec.build(args);
  for (final vals in assignments) {
    final pins = <core.Predicate>[
      for (var k = 0; k < spec.arity; k++) eq(v(_vars[k]), lit(w, vals[k]))
    ];
    final want = spec.reference(vals.sublist(0, spec.arity));
    final core.Predicate same, differs;
    if (spec.outWidth == null) {
      final t = term, f = core.PNot(term);
      if (want == BigInt.one) {
        same = t;
        differs = f;
      } else {
        same = f;
        differs = t;
      }
    } else {
      final ow = spec.outWidth!;
      same = eq(term, lit(ow, want));
      differs = neq(term, lit(ow, want));
    }
    final sat = [...pins, same];
    final r = BvTactic.solve(sat, e);
    final m = r.model();
    expect(m, isNotNull,
        reason: '${spec.name} w=$w $vals: reference answer is not SAT: $r');
    for (var k = 0; k < spec.arity; k++) {
      expect(m!.get(_vars[k])!.asBvU128(), equals(vals[k]),
          reason: '${spec.name} model reads back the pinned input');
    }
    pins.add(differs);
    expect(BvTactic.solve(pins, e), equals(const Unsat()),
        reason: '${spec.name} w=$w $vals: a different result is possible');
  }
}

/// Is `lhs = rhs` valid? `Unsat` of the negation is the proof, and
/// this tactic only reports `Unsat` after `drat-check` accepted its
/// DRAT proof.
void _proved(
    core.SortEnv e, String name, core.Predicate lhs, core.Predicate rhs) {
  expect(BvTactic.solve([neq(lhs, rhs)], e), equals(const Unsat()),
      reason: '$name: identity not certified');
}

core.Predicate x() => v('x');

core.Predicate y() => v('y');

/// `x * -1 = -x`: a multiplier chain against a negation.
(core.SortEnv, core.Predicate) _negOneMiter(int w) {
  final p = neq(
      app('bvmul', [
        x(),
        app('bvnot', [lit(w, BigInt.zero)])
      ]),
      app('bvneg', [x()]));
  return (envOf(2, w), p);
}

/// Like [BvTactic.solve] but with an explicit `drat-check` work
/// budget. Only tests use this; the public tactic always runs at the
/// defaults.
SolverResult _solveWithBudget(
    List<core.Predicate> assertions, core.SortEnv e, int maxWork) {
  final l = Lowering(e);
  final edges = l.lowerAll(assertions);
  return l.decide(edges, kernel.Limits(maxWork: maxWork));
}

/// The constant value of a lowered all-constant bit-vector.
BigInt _constantValue(bb.BitVec b) {
  var sum = BigInt.zero;
  for (var i = 0; i < b.bits.length; i++) {
    final e = b.bits[i];
    expect(e.isConstant(), isTrue, reason: 'literal bit $i is not a constant');
    if (i < 128) {
      if (e == bb.Edge.True) {
        sum += BigInt.one << i;
      }
    } else {
      expect(e, equals(bb.Edge.False),
          reason: 'bits above 128 of a decimal literal are zero');
    }
  }
  return sum;
}

bool _boolTerm(core.Predicate p, bool a, bool b, bool c) {
  final e = {
    'a': const core.SortBool(),
    'b': const core.SortBool(),
    'c': const core.SortBool(),
  };
  final l = Lowering(e);
  final t = l.term(p);
  if (t is! TermBool) {
    fail('not Boolean');
  }
  // Inputs were created in name order: a, b, c.
  return l.aig.eval(t.edge, [a, b, c]);
}
