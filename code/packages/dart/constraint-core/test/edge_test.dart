/// Edge cases the reference suite does not pin: rational
/// normalization, NNF/CNF shapes and idempotence, quantifier
/// shadowing, every sort error and display string, and resource
/// limits.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart';
import 'package:test/test.dart';

Predicate vx() => const PVar('x');
Predicate vy() => const PVar('y');

void main() {
  group('rational corners', () {
    test('normalization table', () {
      (BigInt, BigInt) norm(int n, int d) {
        final r = Rational.of(BigInt.from(n), BigInt.from(d));
        return (r.num, r.den);
      }

      expect(norm(6, -9), equals((BigInt.from(-2), BigInt.from(3))));
      expect(norm(-6, -9), equals((BigInt.two, BigInt.from(3))));
      expect(norm(-6, 9), equals((BigInt.from(-2), BigInt.from(3))));
      expect(norm(7, 1), equals((BigInt.from(7), BigInt.one)));
      expect(norm(0, -5), equals((BigInt.zero, BigInt.one)));
      expect(Rational.fromInt(BigInt.from(-7)).toString(), equals('-7'));
      final r = Rational.of(BigInt.from(-1), BigInt.two);
      expect('$r', equals('-1/2'));
      expect(r, equals(Rational.of(BigInt.from(-2), BigInt.from(4))));
      expect(r.hashCode,
          equals(Rational.of(BigInt.from(-2), BigInt.from(4)).hashCode));
      expect(r == 'not a rational', isFalse);
    });

    test('i128 boundaries', () {
      final max = (BigInt.one << 127) - BigInt.one;
      expect(PInt(max).toString(), equals('$max'));
      expect(PInt(minI128).toString(), equals('$minI128'));
      // Just inside the boundary normalizes; on it refuses.
      final r = Rational.of(minI128 + BigInt.one, max);
      expect(r.den > BigInt.zero, isTrue);
      expect(
          () => Rational.of(minI128, minI128), throwsA(isA<ArgumentError>()));
    });
  });

  group('nnf shapes', () {
    test('negations stick only to atoms', () {
      // Not over structural operators keeps the wrapper (just
      // recursed inside).
      final q = PNot(PForall(
          variable: 'x',
          sort: const SortInt(),
          body: PNot(PGe(vx(), PInt(BigInt.zero)))));
      // The outer Not stays (quantifiers are opaque to NNF); the
      // inner ¬(x ≥ 0) becomes (x < 0).
      expect(
          q.toNnf(),
          equals(PNot(PForall(
              variable: 'x',
              sort: const SortInt(),
              body: PLt(vx(), PInt(BigInt.zero))))));
      final a = PNot(PApply(f: 'f', args: [vx()]));
      expect(a.toNnf(), equals(a));
      final ite = PNot(PIte(vx(), vy(), vx()));
      expect(ite.toNnf(), equals(PNot(PIte(vx(), vy(), vx()))));
    });

    test('nnf is idempotent', () {
      final p = PNot(PImplies(PAnd([vx(), PNot(vy())]),
          PIff(PGe(vx(), PInt(BigInt.one)), PLe(vy(), PInt(BigInt.two)))));
      final once = p.toNnf();
      expect(once.toNnf(), equals(once));
      // No Not remains above a compound operator.
      var compounds = 0;
      void check(Predicate q, bool underNot) {
        if (q is PNot) {
          final inner = q.inner;
          expect(
              inner is PBool ||
                  inner is PVar ||
                  inner is PInt ||
                  inner is PReal ||
                  inner is PEq ||
                  inner is PNEq ||
                  inner is PLe ||
                  inner is PLt ||
                  inner is PGe ||
                  inner is PGt ||
                  inner is PForall ||
                  inner is PExists ||
                  inner is PApply ||
                  inner is PAdd ||
                  inner is PSub ||
                  inner is PMul ||
                  inner is PIte ||
                  inner is PSelect ||
                  inner is PStore,
              isTrue,
              reason: 'Not($inner)');
          check(inner, true);
        } else if (q is PAnd) {
          compounds += 1;
          for (final s in q.parts) {
            check(s, false);
          }
        } else if (q is POr) {
          compounds += 1;
          for (final s in q.parts) {
            check(s, false);
          }
        }
      }

      check(once, false);
      expect(compounds > 0, isTrue);
    });

    test('iff expands both ways', () {
      final a = const PVar('a');
      final b = const PVar('b');
      final p = PIff(a, b).toNnf();
      // (¬a ∨ b) ∧ (¬b ∨ a)
      expect(
          p,
          equals(Predicate.and([
            Predicate.or([Predicate.not(a), b]),
            Predicate.or([Predicate.not(b), a]),
          ])));
    });
  });

  group('cnf shapes', () {
    test('already cnf passes through', () {
      final clause = POr([vx(), PNot(vy())]);
      expect(clause.toCnf(), equals(clause));
      final atom = PLt(vx(), vy());
      expect(atom.toCnf(), equals(atom));
    });

    test('budget error text is exact', () {
      final arms = <Predicate>[];
      for (var i = 0; i < 15; i++) {
        arms.add(Predicate.and([PVar('a$i'), PVar('b$i')]));
      }
      try {
        Predicate.or(arms).toCnf();
        fail('accepted explosive cnf');
      } on FormatException catch (e) {
        expect(
            e.message,
            equals('CNF clause limit (10000) exceeded — predicate requires too '
                'many clauses for naive distribution; use Tseitin encoding or '
                'simplify before calling to_cnf'));
      }
    });

    test('limits have the reference values', () {
      expect(maxCnfClauses, equals(10000));
      expect(maxPredicateDepth, equals(500));
    });
  });

  group('simplify shapes', () {
    test('flattens and dedups nested operators', () {
      final p = POr([
        POr([vx(), vy()]),
        vy(),
        const PBool(false),
      ]);
      // Dedup runs on the unflattened parts (all distinct), then the
      // smart constructor flattens: no second dedup pass.
      expect(p.simplify(), equals(POr([vx(), vy(), vy()])));
      final q = PAnd([
        const PBool(true),
        PAnd([vx(), vx()]),
      ]);
      // The inner And dedups and unwraps first, then the outer drops
      // `true` and unwraps.
      expect(q.simplify(), equals(vx()));
    });

    test('simplify is idempotent', () {
      final p = PAnd([
        PNot(PNot(vx())),
        POr([vy(), vy(), const PBool(false)]),
        PIte(const PBool(true), vx(), vy()),
      ]);
      final once = p.simplify();
      expect(once.simplify(), equals(once));
      expect(once, equals(PAnd([vx(), vy()])));
    });

    test('ite with variable condition simplifies arms', () {
      final p = PIte(vx(), PNot(PNot(vy())), PAnd([vy(), vy()]));
      expect(p.simplify(), equals(PIte(vx(), vy(), vy())));
    });
  });

  group('free variable scoping', () {
    test('shadowing restores outer bindings', () {
      // (∀x. x) ∧ x — the second x is free.
      final p = PAnd([
        PForall(variable: 'x', sort: const SortInt(), body: vx()),
        vx(),
      ]);
      expect(p.freeVars().toList(), equals(['x']));
      // Nested same-name binders hide everything.
      final q = PForall(
          variable: 'x',
          sort: const SortInt(),
          body: PExists(variable: 'x', sort: const SortInt(), body: vx()));
      expect(q.freeVars(), isEmpty);
    });

    test('collects from every corner', () {
      final p = PApply(f: 'f', args: [
        PSelect(arr: const PVar('arr'), idx: const PVar('i')),
        PStore(
            arr: const PVar('arr'),
            idx: PInt(BigInt.zero),
            val: const PVar('v')),
        PMul(coef: BigInt.two, term: const PVar('m')),
        PSub(const PVar('s'), PInt(BigInt.one)),
      ]);
      expect(p.freeVars().toList(), equals(['arr', 'i', 'm', 's', 'v']));
      expect(PImplies(vx(), PIff(vx(), vy())).freeVars().toList(),
          equals(['x', 'y']));
      expect(PReal(Rational.fromInt(BigInt.one)).freeVars(), isEmpty);
    });
  });

  group('depth shapes', () {
    test('nary and structural operators', () {
      expect(depthOf(POr([vx(), vy()])), equals(1));
      expect(depthOf(PAdd([vx(), vy()])), equals(1));
      expect(depthOf(PApply(f: 'f', args: [])), equals(1));
      expect(depthOf(PMul(coef: BigInt.two, term: vx())), equals(1));
      expect(depthOf(PIte(vx(), PNot(vy()), const PBool(true))), equals(2));
      expect(
          depthOf(PStore(
              arr: const PVar('a'), idx: PNot(vx()), val: const PBool(true))),
          equals(2));
      expect(
          depthOf(
              PExists(variable: 'x', sort: const SortInt(), body: PNot(vx()))),
          equals(2));
    });

    test('deep trees saturate at int64 max', () {
      Predicate p = const PBool(true);
      for (var i = 0; i < 600; i++) {
        p = PNot(p);
      }
      expect(depthOf(p), equals(0x7FFFFFFFFFFFFFFF));
    });
  });

  group('sort inference errors', () {
    test('every error displays', () {
      const u = UnknownVar('z');
      expect('$u', equals('unknown variable: z'));
      expect(u, equals(const UnknownVar('z')));
      expect(u.hashCode, equals(const UnknownVar('z').hashCode));
      const m =
          SortMismatch(expected: SortBool(), got: SortInt(), op: 'and/or');
      expect('$m', equals('and/or: expected Bool, got Int'));
      expect(
          m,
          equals(const SortMismatch(
              expected: SortBool(), got: SortInt(), op: 'and/or')));
      expect(
          m,
          isNot(equals(const SortMismatch(
              expected: SortBool(), got: SortInt(), op: 'or'))));
      const i = Indeterminate('why');
      expect('$i', equals('indeterminate sort: why'));
      expect(i, equals(const Indeterminate('why')));
    });

    test('arithmetic and comparison mismatches', () {
      final env = SortEnv();
      // Mixed Int/Real add.
      try {
        inferSort(
            PAdd([PInt(BigInt.one), PReal(Rational.fromInt(BigInt.one))]), env);
        fail('accepted mixed add');
      } on SortError catch (e) {
        expect(
            e,
            equals(const SortMismatch(
                expected: SortInt(), got: SortReal(), op: 'add')));
      }
      // Bool comparison.
      try {
        inferSort(PLe(const PBool(true), const PBool(false)), env);
        fail('accepted bool comparison');
      } on SortError catch (e) {
        expect(
            e,
            equals(const SortMismatch(
                expected: SortInt(), got: SortBool(), op: 'comparison')));
      }
      // Mixed comparison.
      try {
        inferSort(PGe(PInt(BigInt.one), const PBool(true)), env);
        fail('accepted mixed comparison');
      } on SortError catch (e) {
        expect(
            e,
            equals(const SortMismatch(
                expected: SortInt(), got: SortBool(), op: 'comparison')));
      }
      // BitVec comparisons are allowed.
      final benv = SortEnv();
      benv['x'] = const SortBitVec(8);
      expect(inferSort(PLt(vx(), vx()), benv), equals(const SortBool()));
    });

    test('ite and quantifier rules', () {
      final env = SortEnv();
      // Non-bool condition.
      try {
        inferSort(PIte(PInt(BigInt.one), vx(), vx()), env);
        fail('accepted int condition');
      } on SortError catch (e) {
        expect(
            e,
            equals(const SortMismatch(
                expected: SortBool(), got: SortInt(), op: 'ite-cond')));
      }
      // Arms disagree.
      try {
        inferSort(
            PIte(const PBool(true), PInt(BigInt.one), const PBool(true)), env);
        fail('accepted disagreeing arms');
      } on SortError catch (e) {
        expect(
            e,
            equals(const SortMismatch(
                expected: SortInt(), got: SortBool(), op: 'ite-arms')));
      }
      // Non-bool quantifier body.
      try {
        inferSort(
            PForall(
                variable: 'x', sort: const SortInt(), body: PInt(BigInt.one)),
            env);
        fail('accepted int body');
      } on SortError catch (e) {
        expect(
            e,
            equals(const SortMismatch(
                expected: SortBool(), got: SortInt(), op: 'quantifier-body')));
      }
      // Apply is indeterminate.
      try {
        inferSort(PApply(f: 'f', args: [vx()]), env);
        fail('accepted apply');
      } on SortError catch (e) {
        expect(e, isA<Indeterminate>());
      }
    });

    test('array rules', () {
      final env = SortEnv();
      env['a'] = const SortArray(idx: SortInt(), val: SortBool());
      expect(
          inferSort(
              PStore(
                  arr: const PVar('a'),
                  idx: PInt(BigInt.zero),
                  val: const PBool(true)),
              env),
          equals(const SortArray(idx: SortInt(), val: SortBool())));
      // Select/store on a non-array.
      try {
        inferSort(PSelect(arr: PInt(BigInt.zero), idx: PInt(BigInt.zero)), env);
        fail('accepted select on int');
      } on SortError catch (e) {
        expect(
            e,
            equals(const SortMismatch(
                expected: SortArray(idx: SortInt(), val: SortInt()),
                got: SortInt(),
                op: 'select')));
      }
      try {
        inferSort(
            PStore(
                arr: const PBool(true),
                idx: PInt(BigInt.zero),
                val: const PBool(true)),
            env);
        fail('accepted store on bool');
      } on SortError catch (e) {
        expect(
            e,
            equals(const SortMismatch(
                expected: SortArray(idx: SortInt(), val: SortInt()),
                got: SortBool(),
                op: 'store')));
      }
    });

    test('implies checks arms after inferring both', () {
      // Differential-caught: an error deep in the second arm
      // surfaces before the first arm's sort is checked.
      final env = SortEnv();
      env['x'] = const SortArray(idx: SortInt(), val: SortInt());
      final p = PIff(PInt(BigInt.one), PIff(vx(), PInt(BigInt.one)));
      try {
        inferSort(p, env);
        fail('accepted ill-sorted iff');
      } on SortError catch (e) {
        expect(
            e,
            equals(const SortMismatch(
                expected: SortBool(),
                got: SortArray(idx: SortInt(), val: SortInt()),
                op: 'implies/iff')));
      }
    });

    test('atoms and misc rules', () {
      final env = SortEnv();
      expect(inferSort(PReal(Rational.fromInt(BigInt.one)), env),
          equals(const SortReal()));
      expect(inferSort(PAdd([]), env), equals(const SortInt()));
      expect(inferSort(PMul(coef: BigInt.two, term: PInt(BigInt.one)), env),
          equals(const SortInt()));
      expect(inferSort(PSub(PInt(BigInt.one), PInt(BigInt.two)), env),
          equals(const SortInt()));
      try {
        inferSort(PNot(PInt(BigInt.one)), env);
        fail('accepted not of int');
      } on SortError catch (e) {
        expect(
            e,
            equals(const SortMismatch(
                expected: SortBool(), got: SortInt(), op: 'not')));
      }
      try {
        inferSort(PImplies(PInt(BigInt.one), const PBool(true)), env);
        fail('accepted implies of int');
      } on SortError catch (e) {
        expect(
            e,
            equals(const SortMismatch(
                expected: SortBool(), got: SortInt(), op: 'implies/iff')));
      }
      // Quantifier shadows the outer env.
      env['x'] = const SortBool();
      final p = PForall(
          variable: 'x',
          sort: const SortInt(),
          body: PGe(vx(), PInt(BigInt.zero)));
      expect(inferSort(p, env), equals(const SortBool()));
      expect(env['x'], equals(const SortBool())); // env untouched
    });
  });

  group('value semantics and uncovered arms', () {
    test('every hash code', () {
      final sorts = [
        const SortBool(),
        const SortInt(),
        const SortReal(),
        const SortBitVec(8),
        const SortArray(idx: SortInt(), val: SortBool()),
        const SortUninterpreted('U'),
      ];
      for (final s in sorts) {
        expect(s.hashCode, equals(s.hashCode));
      }
      expect(
          const SortUninterpreted('U'), equals(const SortUninterpreted('U')));
      expect(const SortUninterpreted('U'),
          isNot(equals(const SortUninterpreted('V'))));
      final preds = [
        const PBool(true),
        const PVar('x'),
        PInt(BigInt.one),
        PReal(Rational.fromInt(BigInt.one)),
        PApply(f: 'f', args: [vx()]),
        PAnd([vx()]),
        POr([vx()]),
        PNot(vx()),
        PImplies(vx(), vy()),
        PIff(vx(), vy()),
        PEq(vx(), vy()),
        PNEq(vx(), vy()),
        PAdd([vx()]),
        PSub(vx(), vy()),
        PMul(coef: BigInt.two, term: vx()),
        PLe(vx(), vy()),
        PLt(vx(), vy()),
        PGe(vx(), vy()),
        PGt(vx(), vy()),
        PIte(vx(), vy(), vx()),
        PForall(variable: 'x', sort: const SortInt(), body: vx()),
        PExists(variable: 'x', sort: const SortInt(), body: vx()),
        PSelect(arr: vx(), idx: vy()),
        PStore(arr: vx(), idx: vy(), val: vx()),
      ];
      for (final p in preds) {
        expect(p.hashCode, equals(p.hashCode));
      }
      expect(
          {
            PInt(BigInt.one),
            PInt(BigInt.one),
            PInt(BigInt.two),
          }.length,
          equals(2));
      const m = SortMismatch(expected: SortBool(), got: SortInt(), op: 'x');
      expect(m.hashCode, equals(m.hashCode));
      const i = Indeterminate('y');
      expect(i.hashCode, equals(i.hashCode));
      expect(Rational.of(BigInt.from(3), BigInt.two).hashCode,
          equals(Rational.of(BigInt.from(3), BigInt.two).hashCode));
    });

    test('raw double negation and negated bool in nnf', () {
      // The smart constructor folds these before toNnf ever sees
      // them, so only raw construction reaches the arms.
      expect(PNot(PNot(vx())).toNnf(), equals(vx()));
      expect(PNot(const PBool(true)).toNnf(), equals(const PBool(false)));
    });

    test('simplify and depth cover ge', () {
      expect(PGe(PNot(PNot(vx())), vy()).simplify(), equals(PGe(vx(), vy())));
      expect(depthOf(PGe(vx(), vy())), equals(1));
    });

    test('inference covers neq', () {
      final env = SortEnv();
      expect(inferSort(PNEq(const PBool(true), const PBool(false)), env),
          equals(const SortBool()));
      try {
        inferSort(PNEq(PInt(BigInt.one), const PBool(true)), env);
        fail('accepted mismatched neq');
      } on SortError catch (e) {
        expect(
            e,
            equals(const SortMismatch(
                expected: SortInt(), got: SortBool(), op: 'eq/neq')));
      }
    });
  });

  group('display shapes', () {
    test('every variant prints', () {
      expect('${PApply(f: 'f', args: [vx(), PInt(BigInt.one)])}',
          equals('(f x 1)'));
      expect('${PApply(f: 'f', args: [])}', equals('(f)'));
      expect('${PAdd([vx(), PInt(BigInt.one)])}', equals('(+ x 1)'));
      expect('${PSub(vx(), vy())}', equals('(- x y)'));
      expect('${PMul(coef: BigInt.from(-2), term: vx())}', equals('(* -2 x)'));
      expect('${PImplies(vx(), vy())}', equals('(=> x y)'));
      expect('${PIff(vx(), vy())}', equals('(= x y)'));
      expect('${PEq(vx(), vy())}', equals('(= x y)'));
      expect('${PNEq(vx(), vy())}', equals('(distinct x y)'));
      expect('${PIte(vx(), vy(), vx())}', equals('(ite x y x)'));
      expect('${PExists(variable: 'y', sort: const SortBool(), body: vy())}',
          equals('(exists ((y Bool)) y)'));
      expect('${PSelect(arr: vx(), idx: vy())}', equals('(select x y)'));
      expect('${PStore(arr: vx(), idx: vy(), val: vx())}',
          equals('(store x y x)'));
      expect('${PAnd([])}', equals('(and)'));
      expect('${POr([])}', equals('(or)'));
      expect(
          '${PReal(Rational.of(BigInt.from(3), BigInt.two))}', equals('3/2'));
    });
  });
}
