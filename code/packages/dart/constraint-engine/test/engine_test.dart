/// Port of the reference `constraint-engine` engine suite (19
/// tests).
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart';
import 'package:test/test.dart';

Engine makeEngine(List<(String, core.Sort)> vars) {
  final e = Engine();
  for (final (name, sort) in vars) {
    e.declareVar(name, sort);
  }
  return e;
}

void main() {
  group('solver result predicates', () {
    test('predicates', () {
      final sat = Sat(Model());
      expect(sat.isSat(), isTrue);
      expect(sat.isUnsat(), isFalse);
      expect(sat.isUnknown(), isFalse);
      expect(sat.model(), isNotNull);

      const unsat = Unsat();
      expect(unsat.isUnsat(), isTrue);
      expect(unsat.isSat(), isFalse);
      expect(unsat.model(), isNull);

      const unk = Unknown('x');
      expect(unk.isUnknown(), isTrue);
      expect(unk.model(), isNull);
    });
  });

  group('model', () {
    test('insert and get', () {
      final m = Model();
      m.insert('x', ValueInt(BigInt.from(42)));
      m.insert('b', const ValueBool(true));
      expect(m.get('x'), equals(ValueInt(BigInt.from(42))));
      expect(m.get('b'), equals(const ValueBool(true)));
      expect(m.get('z'), isNull);
      expect(m.length, equals(2));
    });

    test('value display', () {
      expect(const ValueBool(true).toString(), equals('true'));
      expect(ValueInt(BigInt.from(-7)).toString(), equals('-7'));
      expect(
          ValueReal(BigInt.from(3), BigInt.from(4)).toString(), equals('3/4'));
      expect(ValueReal(BigInt.from(5), BigInt.one).toString(), equals('5'));
    });
  });

  group('empty conjunction', () {
    test('empty assertions is sat', () {
      final e = makeEngine([
        ('x', const core.SortInt()),
      ]);
      final r = e.checkSat();
      expect(r.isSat(), isTrue);
    });
  });

  group('unsupported logic sort', () {
    test('unsupported logic returns unknown', () {
      final e = makeEngine([
        ('x', const core.SortInt()),
      ]);
      e.setLogic(core.Logic.QF_LRA);
      e.assertPred(core.PGe(const core.PVar('x'), core.PInt(BigInt.zero)));
      expect(e.checkSat().isUnknown(), isTrue);
    });

    test('unsupported sort returns unknown', () {
      final e = makeEngine([
        ('x', const core.SortReal()),
      ]);
      e.assertPred(core.PGe(const core.PVar('x'), core.PInt(BigInt.zero)));
      expect(e.checkSat().isUnknown(), isTrue);
    });

    test('quantifier returns unknown', () {
      final e = makeEngine([]);
      e.assertPred(core.PForall(
          variable: 'x',
          sort: const core.SortInt(),
          body: core.PGe(const core.PVar('x'), core.PInt(BigInt.zero))));
      expect(e.checkSat().isUnknown(), isTrue);
    });
  });

  group('pure bool', () {
    test('trivial bool true is sat', () {
      final e = makeEngine([
        ('b', const core.SortBool()),
      ]);
      e.assertPred(const core.PBool(true));
      expect(e.checkSat().isSat(), isTrue);
    });

    test('trivial bool false is unsat', () {
      final e = makeEngine([
        ('b', const core.SortBool()),
      ]);
      e.assertPred(const core.PBool(false));
      expect(e.checkSat().isUnsat(), isTrue);
    });
  });

  group('lia simple range', () {
    test('lia range sat', () {
      // x ≥ 0 ∧ x ≤ 100  →  SAT (x = 0 is a witness)
      final e = makeEngine([
        ('x', const core.SortInt()),
      ]);
      e.assertPred(core.PGe(const core.PVar('x'), core.PInt(BigInt.zero)));
      e.assertPred(core.PLe(const core.PVar('x'), core.PInt(BigInt.from(100))));
      final r = e.checkSat();
      expect(r.isSat(), isTrue);
      final m = r.model()!;
      final x = m.get('x')!.asInt()!;
      expect(x >= BigInt.zero && x <= BigInt.from(100), isTrue,
          reason: 'model x=$x not in [0,100]');
    });

    test('lia contradiction is unsat', () {
      // x ≥ 10 ∧ x ≤ 5  →  UNSAT
      final e = makeEngine([
        ('x', const core.SortInt()),
      ]);
      e.assertPred(core.PGe(const core.PVar('x'), core.PInt(BigInt.from(10))));
      e.assertPred(core.PLe(const core.PVar('x'), core.PInt(BigInt.from(5))));
      expect(e.checkSat().isUnsat(), isTrue);
    });

    test('lia equality sat', () {
      // x = 42  →  SAT (x = 42)
      final e = makeEngine([
        ('x', const core.SortInt()),
      ]);
      e.assertPred(core.PEq(const core.PVar('x'), core.PInt(BigInt.from(42))));
      final r = e.checkSat();
      expect(r.isSat(), isTrue);
      final x = r.model()!.get('x')!.asInt()!;
      expect(x, equals(BigInt.from(42)));
    });

    test('lia disequality sat', () {
      // x ≠ 0  →  SAT (x = 1 is a witness)
      final e = makeEngine([
        ('x', const core.SortInt()),
      ]);
      e.assertPred(core.PNEq(const core.PVar('x'), core.PInt(BigInt.zero)));
      expect(e.checkSat().isSat(), isTrue);
    });

    test('lia two variable sum', () {
      // x ≥ 0 ∧ y ≥ 0 ∧ x + y ≤ 100  →  SAT
      final e = makeEngine([
        ('x', const core.SortInt()),
        ('y', const core.SortInt()),
      ]);
      e.assertPred(core.PGe(const core.PVar('x'), core.PInt(BigInt.zero)));
      e.assertPred(core.PGe(const core.PVar('y'), core.PInt(BigInt.zero)));
      e.assertPred(core.PLe(
          core.PAdd([const core.PVar('x'), const core.PVar('y')]),
          core.PInt(BigInt.from(100))));
      final r = e.checkSat();
      expect(r.isSat(), isTrue, reason: 'expected SAT, got $r');
      final m = r.model()!;
      final x = m.get('x')!.asInt()!;
      final y = m.get('y')!.asInt()!;
      expect(x >= BigInt.zero && y >= BigInt.zero && x + y <= BigInt.from(100),
          isTrue,
          reason: 'model violated: x=$x y=$y');
    });

    test('lia strict lt sat', () {
      // x > 5  →  SAT (x = 6 is a witness)
      final e = makeEngine([
        ('x', const core.SortInt()),
      ]);
      e.assertPred(core.PGt(const core.PVar('x'), core.PInt(BigInt.from(5))));
      final r = e.checkSat();
      expect(r.isSat(), isTrue);
      final x = r.model()!.get('x')!.asInt()!;
      expect(x > BigInt.from(5), isTrue, reason: 'expected x > 5, got x=$x');
    });

    test('lia strict contradiction', () {
      // x > 5 ∧ x < 6 → UNSAT over integers (no integer between 5 and 6)
      final e = makeEngine([
        ('x', const core.SortInt()),
      ]);
      e.assertPred(core.PGt(const core.PVar('x'), core.PInt(BigInt.from(5))));
      e.assertPred(core.PLt(const core.PVar('x'), core.PInt(BigInt.from(6))));
      expect(e.checkSat().isUnsat(), isTrue);
    });
  });

  group('snapshot restore', () {
    test('snapshot restore', () {
      final e = makeEngine([
        ('x', const core.SortInt()),
      ]);
      e.assertPred(core.PGe(const core.PVar('x'), core.PInt(BigInt.zero)));
      final snap = e.snapshot();
      e.assertPred(core.PLe(const core.PVar('x'), core.PInt(BigInt.from(-1))));
      // After adding a contradiction the engine is UNSAT.
      expect(e.checkSat().isUnsat(), isTrue);
      // Restoring the snapshot brings back SAT.
      final e2 = snap;
      expect(e2.checkSat().isSat(), isTrue);
    });
  });

  group('eval helpers', () {
    test('eval bool literals', () {
      final m = Model();
      expect(evalBool(const core.PBool(true), m), isTrue);
      // Three-valued connectives: unknown is never quietly false.
      const unk = core.PVar('undeclared');
      final notUnk = core.PNot(unk);
      expect(evalIntOrBool(notUnk, m), equals(const EvalUnknown()));
      const t = core.PBool(true);
      const f = core.PBool(false);
      expect(
          evalIntOrBool(core.PAnd([unk, t]), m), equals(const EvalUnknown()));
      expect(
          evalIntOrBool(core.PAnd([unk, f]), m), equals(const EvalBool(false)));
      expect(evalIntOrBool(core.POr([unk, f]), m), equals(const EvalUnknown()));
      expect(
          evalIntOrBool(core.POr([unk, t]), m), equals(const EvalBool(true)));
      core.Predicate imp(core.Predicate a, core.Predicate b) =>
          core.PImplies(a, b);
      expect(evalIntOrBool(imp(f, unk), m), equals(const EvalBool(true)));
      expect(evalIntOrBool(imp(unk, t), m), equals(const EvalBool(true)));
      expect(evalIntOrBool(imp(t, f), m), equals(const EvalBool(false)));
      expect(evalIntOrBool(imp(t, unk), m), equals(const EvalUnknown()));
      expect(evalIntOrBool(core.PIff(unk, t), m), equals(const EvalUnknown()));
      expect(
          evalIntOrBool(core.PIte(unk, t, f), m), equals(const EvalUnknown()));
      // Exact arithmetic: overflow is unknown, not a clamped value.
      final max = core.PInt((BigInt.one << 127) - BigInt.one);
      final one = core.PInt(BigInt.one);
      expect(
          evalIntOrBool(core.PAdd([max, one]), m), equals(const EvalUnknown()));
      expect(evalIntOrBool(core.PSub(core.PInt(-(BigInt.one << 127)), one), m),
          equals(const EvalUnknown()));
      expect(evalIntOrBool(core.PMul(coef: BigInt.two, term: max), m),
          equals(const EvalUnknown()));
      // A grounded Bool (an integer) meets a Boolean by truth value.
      final eq = core.PEq(core.PInt(BigInt.one), t);
      expect(evalIntOrBool(eq, m), equals(const EvalBool(true)));
      final neq = core.PNEq(f, core.PInt(BigInt.zero));
      expect(evalIntOrBool(neq, m), equals(const EvalBool(false)));
      expect(truth(core.PInt(BigInt.two), m), equals(true));
      expect(evalBool(const core.PBool(false), m), isFalse);
    });

    test('eval add and compare', () {
      final m = Model();
      m.insert('x', ValueInt(BigInt.from(10)));
      m.insert('y', ValueInt(BigInt.from(5)));
      // x + y = 15 ≥ 10
      final p = core.PGe(
          core.PAdd([const core.PVar('x'), const core.PVar('y')]),
          core.PInt(BigInt.from(10)));
      expect(evalBool(p, m), isTrue);
    });
  });
}
