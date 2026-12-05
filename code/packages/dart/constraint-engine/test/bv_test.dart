/// Port of the reference `constraint-engine` BV suite (5 tests).
library;

import 'package:coding_adventures_bit_blaster/bit_blaster.dart' as bb;
import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart';
import 'package:test/test.dart';

core.SortEnv envOf(List<(String, core.Sort)> decls) => {
      for (final (n, s) in decls) n: s,
    };

core.Predicate v(String n) => core.PVar(n);

core.Predicate app(String f, List<core.Predicate> args) =>
    core.PApply(f: f, args: args);

void main() {
  test('sat with a model', () {
    // x + 1 = 5 over 8 bits.
    final e = envOf([
      ('x', const core.SortBitVec(8)),
      ('p', const core.SortBool()),
    ]);
    final a = core.PEq(app('bvadd', [v('x'), v('#x01')]), v('#x05'));
    final r = BvTactic.solve([a], e);
    final m = r.model()!;
    expect(m.get('x')!.asBvU128(), equals(BigInt.from(4)));
    expect(m.get('p'), equals(const ValueBool(false)),
        reason: 'unconstrained variables still get a value');
  });

  test('unsat is certified', () {
    // a - b ≠ a + (-b) over 16 bits: UNSAT, and the kernel must
    // agree.
    final e = envOf([
      ('a', const core.SortBitVec(16)),
      ('b', const core.SortBitVec(16)),
    ]);
    final a = core.PNEq(
        app('bvsub', [v('a'), v('b')]),
        app('bvadd', [
          v('a'),
          app('bvneg', [v('b')])
        ]));
    expect(BvTactic.solve([a], e), equals(const Unsat()));
  });

  test('refusals are unknown', () {
    String unknown(core.SortEnv e, core.Predicate p) {
      final r = BvTactic.solve([p], e);
      if (r is Unknown) {
        return r.reason;
      }
      fail('expected Unknown, got $r');
    }

    final e = envOf([
      ('x', const core.SortBitVec(4)),
    ]);
    expect(
        unknown(envOf([('n', const core.SortInt())]), const core.PBool(true)),
        contains('sort Int'));
    expect(
        unknown(
            envOf([('x', const core.SortBitVec(513))]), const core.PBool(true)),
        contains('width 513'));
    core.Predicate deep = const core.PBool(true);
    for (var i = 0; i < 600; i++) {
      deep = core.PNot(deep);
    }
    expect(unknown(e, deep), contains('deeper'));
    expect(unknown(e, v('x')), contains('bit-vector where a Boolean'));
    expect(unknown(e, core.PLe(core.PInt(BigInt.one), core.PInt(BigInt.two))),
        contains('not supported'));
    // A declared name that looks like a literal would be misread:
    // refuse.
    final tricky = envOf([
      ('#b1', const core.SortBitVec(1)),
    ]);
    final p = core.PEq(v('#b1'), v('#b0'));
    expect(unknown(tricky, p), contains('reserved for bit-vector literals'));
  });

  test('size and work caps', () {
    String unknown(core.SortEnv e, core.Predicate p) {
      final r = BvTactic.solve([p], e);
      if (r is Unknown) {
        return r.reason;
      }
      fail('expected Unknown, got $r');
    }

    // One 512-bit multiplier is far beyond the node cap.
    final e = envOf([
      ('x', const core.SortBitVec(512)),
      ('y', const core.SortBitVec(512)),
    ]);
    final mul = app('bvmul', [v('x'), v('y')]);
    expect(unknown(e, core.PEq(mul, v('x'))), contains('MAX_AIG_NODES'));
    // A 64-bit multiplier repeated many times: free in size
    // (structural hashing), not in work.
    final e2 = envOf([
      ('x', const core.SortBitVec(64)),
      ('y', const core.SortBitVec(64)),
    ]);
    final mul2 = app('bvmul', [v('x'), v('y')]);
    final same = core.PEq(mul2, mul2);
    final many = core.PAnd(List.filled(200, same));
    expect(unknown(e2, many), contains('MAX_GATE_CALLS'));
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('literal forms', () {
    expect(literal('#b10'), equals(bb.BitVec.constant(2, BigInt.two)));
    expect(literal('#x1f'), equals(bb.BitVec.constant(8, BigInt.from(0x1f))));
    for (final bad in ['#b', '#q1', '#b102', '#xg']) {
      try {
        literal(bad);
        fail('accepted $bad');
      } on Object {
        // Expected (private lowering error).
      }
    }
    try {
      literal('#x${'f' * 200}');
      fail('accepted wide literal');
    } on Object catch (e) {
      expect('$e', contains('width 800'));
    }
    bb.BitVec lit(String n, int w) =>
        indexedLiteral([v(n), core.PInt(BigInt.from(w))]);
    expect(lit('bv5', 8), equals(bb.BitVec.constant(8, BigInt.from(5))));
    try {
      lit('bv16', 4);
      fail('accepted unfit literal');
    } on Object catch (e) {
      expect('$e', contains('does not fit'));
    }
    for (final bad in ['bvx', 'foo', 'bv']) {
      try {
        lit(bad, 4);
        fail('accepted $bad');
      } on Object {
        // Expected.
      }
    }
    try {
      lit('bv1', -4);
      fail('accepted negative width');
    } on Object catch (e) {
      expect('$e', contains('width -4'));
    }
    try {
      lit('bv1', 0);
      fail('accepted zero width');
    } on Object catch (e) {
      expect('$e', contains('width 0'));
    }
    try {
      lit('bv340282366920938463463374607431768211456', 4);
      fail('accepted huge literal');
    } on Object catch (e) {
      expect('$e', contains('beyond 128'));
    }
    try {
      indexedLiteral([v('bv1')]);
      fail('accepted short form');
    } on Object {
      // Expected.
    }
  });
}
