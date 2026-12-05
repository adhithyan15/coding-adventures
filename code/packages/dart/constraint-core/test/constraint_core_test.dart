/// Port of the reference `constraint-core` suite (47 tests).
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart';
import 'package:test/test.dart';

Predicate vx() => const PVar('x');
Predicate vy() => const PVar('y');
Predicate lit(int n) => PInt(BigInt.from(n));

void main() {
  group('sort logic theory display', () {
    test('sort display', () {
      expect('${const SortBool()}', equals('Bool'));
      expect('${const SortInt()}', equals('Int'));
      expect('${const SortReal()}', equals('Real'));
      expect('${const SortBitVec(8)}', equals('(_ BitVec 8)'));
      expect('${const SortArray(idx: SortInt(), val: SortBool())}',
          equals('(Array Int Bool)'));
      expect('${const SortUninterpreted('MyType')}', equals('MyType'));
    });

    test('logic display', () {
      final cases = [
        (Logic.QF_Bool, 'QF_Bool'),
        (Logic.QF_LIA, 'QF_LIA'),
        (Logic.QF_LRA, 'QF_LRA'),
        (Logic.QF_BV, 'QF_BV'),
        (Logic.QF_AUFLIA, 'QF_AUFLIA'),
        (Logic.LIA, 'LIA'),
        (Logic.ALL, 'ALL'),
      ];
      for (final (l, expected) in cases) {
        expect('$l', equals(expected));
      }
    });

    test('theory set membership', () {
      // Each variant is constructible and hash/equals work.
      final s = <Theory>{
        Theory.Bool,
        Theory.LIA,
        Theory.LRA,
        Theory.Arrays,
        Theory.BitVectors,
        Theory.EUF,
        Theory.Strings,
        Theory.NRA,
        Theory.FP,
      };
      expect(s.length, equals(9));
    });
  });

  group('rational', () {
    test('reduces via gcd', () {
      final r = Rational.of(BigInt.from(4), BigInt.from(6));
      expect((r.num, r.den), equals((BigInt.from(2), BigInt.from(3))));
    });

    test('normalises negative denominator', () {
      final r = Rational.of(BigInt.one, BigInt.from(-2));
      expect((r.num, r.den), equals((BigInt.from(-1), BigInt.two)));
    });

    test('zero numerator', () {
      final r = Rational.of(BigInt.zero, BigInt.from(5));
      // 0/5 reduces to 0/1.
      expect((r.num, r.den), equals((BigInt.zero, BigInt.one)));
      expect(r, equals(Rational.fromInt(BigInt.zero)));
    });

    test('panics on zero denominator', () {
      expect(
          () => Rational.of(BigInt.one, BigInt.zero),
          throwsA(isA<ArgumentError>().having(
              (e) => e.message, 'message', contains('division by zero'))));
    });

    test('panics on min numerator', () {
      // i128::MIN can't be safely negated; reject explicitly.
      expect(
          () => Rational.of(minI128, BigInt.one),
          throwsA(isA<ArgumentError>().having((e) => e.message, 'message',
              contains('numerator must not be i128::MIN'))));
    });

    test('panics on min denominator', () {
      expect(
          () => Rational.of(BigInt.one, minI128),
          throwsA(isA<ArgumentError>().having((e) => e.message, 'message',
              contains('denominator must not be i128::MIN'))));
    });

    test('handles extreme but safe values', () {
      // i128::MAX and i128::MIN+1 are both safe (magnitudes fit).
      final maxI128 = (BigInt.one << 127) - BigInt.one;
      var r = Rational.of(maxI128, BigInt.one);
      expect((r.num, r.den), equals((maxI128, BigInt.one)));
      r = Rational.of(minI128 + BigInt.one, BigInt.one);
      expect((r.num, r.den), equals((minI128 + BigInt.one, BigInt.one)));
      // Negative denominator near the boundary.
      r = Rational.of(BigInt.one, -maxI128);
      expect((r.num, r.den), equals((BigInt.from(-1), maxI128)));
    });

    test('display', () {
      expect('${Rational.of(BigInt.from(3), BigInt.one)}', equals('3'));
      expect('${Rational.of(BigInt.one, BigInt.two)}', equals('1/2'));
      expect('${Rational.fromInt(BigInt.from(7))}', equals('7'));
    });
  });

  group('smart constructors', () {
    test('and empty is true', () {
      expect(Predicate.and([]), equals(const PBool(true)));
    });

    test('and single unwraps', () {
      expect(Predicate.and([vx()]), equals(vx()));
    });

    test('and flattens nested ands', () {
      final inner = PAnd([vx(), vy()]);
      final outer = Predicate.and([inner, lit(0)]);
      expect(outer, equals(PAnd([vx(), vy(), lit(0)])),
          reason: 'expected And, got $outer');
    });

    test('and drops true operands and short circuits false', () {
      expect(Predicate.and([const PBool(true), vx()]), equals(vx()));
      expect(Predicate.and([const PBool(false), vx()]),
          equals(const PBool(false)));
    });

    test('or empty is false', () {
      expect(Predicate.or([]), equals(const PBool(false)));
    });

    test('or drops false operands and short circuits true', () {
      expect(Predicate.or([const PBool(false), vx()]), equals(vx()));
      expect(
          Predicate.or([const PBool(true), vx()]), equals(const PBool(true)));
    });

    test('not double negation eliminates', () {
      final p = Predicate.not(Predicate.not(vx()));
      expect(p, equals(vx()));
    });

    test('not constant folds', () {
      expect(Predicate.not(const PBool(true)), equals(const PBool(false)));
      expect(Predicate.not(const PBool(false)), equals(const PBool(true)));
    });
  });

  group('display', () {
    test('simple predicates', () {
      expect('${lit(42)}', equals('42'));
      expect('${vx()}', equals('x'));
      expect('${const PBool(true)}', equals('true'));
      expect('${const PBool(false)}', equals('false'));
      final p = Predicate.and([
        PGe(vx(), lit(1)),
        PLe(vx(), lit(100)),
      ]);
      expect('$p', equals('(and (>= x 1) (<= x 100))'));
    });

    test('quantifiers', () {
      final p = PForall(
          variable: 'x', sort: const SortInt(), body: PGe(vx(), lit(0)));
      expect('$p', equals('(forall ((x Int)) (>= x 0))'));
    });
  });

  group('nnf', () {
    test('pushes not through and', () {
      final p = Predicate.not(Predicate.and([vx(), vy()]));
      final nnf = p.toNnf();
      // Expected: (or (not x) (not y))
      expect(nnf, isA<POr>(), reason: 'expected Or after NNF, got $nnf');
      final parts = (nnf as POr).parts;
      expect(parts.length, equals(2));
      expect(parts[0], equals(Predicate.not(vx())));
      expect(parts[1], equals(Predicate.not(vy())));
    });

    test('pushes not through or', () {
      final p = Predicate.not(Predicate.or([vx(), vy()]));
      final nnf = p.toNnf();
      expect(nnf, isA<PAnd>(), reason: 'expected And after NNF, got $nnf');
      expect((nnf as PAnd).parts.length, equals(2));
    });

    test('eliminates double negation', () {
      final p = Predicate.not(Predicate.not(vx()));
      expect(p.toNnf(), equals(vx()));
    });

    test('negates atomic comparisons', () {
      // ¬(x < y) ≡ x ≥ y
      final lt = PLt(vx(), vy());
      final nnf = PNot(lt).toNnf();
      expect(nnf, equals(PGe(vx(), vy())));
    });

    test('pushes not through iff', () {
      // ¬(a ⇔ b) must not keep a Not around a compound: its NNF is
      // the XOR clauses (a ∨ b) ∧ (¬a ∨ ¬b).
      final a = const PVar('a');
      final b = const PVar('b');
      final p = PNot(PIff(a, b));
      final expected = Predicate.and([
        Predicate.or([a, b]),
        Predicate.or([Predicate.not(a), Predicate.not(b)]),
      ]);
      expect(p.toNnf(), equals(expected));
      expect(p.toCnf(), equals(expected));
    });

    test('translates implies', () {
      // (=> x y) ≡ (or (not x) y)
      final p = PImplies(vx(), vy());
      final nnf = p.toNnf();
      expect(nnf, isA<POr>(),
          reason: 'expected Or after Implies NNF, got $nnf');
      final parts = (nnf as POr).parts;
      expect(parts.length, equals(2));
      expect(parts[0], equals(Predicate.not(vx())));
      expect(parts[1], equals(vy()));
    });
  });

  group('cnf', () {
    test('distributes or over and', () {
      // (or (and a b) c) → (and (or a c) (or b c))
      final a = const PVar('a');
      final b = const PVar('b');
      final c = const PVar('c');
      final p = Predicate.or([
        Predicate.and([a, b]),
        c
      ]);
      final cnf = p.toCnf();
      expect(cnf, isA<PAnd>(),
          reason: 'expected And-of-Ors after CNF, got $cnf');
      final clauses = (cnf as PAnd).parts;
      expect(clauses.length, equals(2));
      expect(clauses.contains(Predicate.or([a, c])), isTrue);
      expect(clauses.contains(Predicate.or([b, c])), isTrue);
    });

    test('idempotent on already cnf input', () {
      final p = Predicate.and([
        Predicate.or([vx(), vy()]),
        Predicate.not(vy()),
      ]);
      final cnf = p.toCnf();
      // Must remain shape-equivalent (And-of-Ors-or-atoms).
      expect(cnf, isA<PAnd>(), reason: 'expected And');
      for (final part in (cnf as PAnd).parts) {
        expect(part is POr || part is PVar || part is PNot, isTrue,
            reason: 'CNF clause should be Or/atom/literal, got $part');
      }
    });

    test('budget exceeded returns err', () {
      // Build an Or of 15 2-element Ands — naive distribution
      // produces 2^15 = 32 768 clauses, exceeding the ceiling.
      final arms = <Predicate>[];
      for (var i = 0; i < 15; i++) {
        arms.add(Predicate.and([PVar('a$i'), PVar('b$i')]));
      }
      final p = Predicate.or(arms);
      expect(() => p.toCnf(), throwsA(isA<FormatException>()),
          reason: 'expected Err when CNF would exceed the ceiling');
    });

    test('depth of atoms is zero', () {
      expect(depthOf(const PBool(true)), equals(0));
      expect(depthOf(PInt(BigInt.from(42))), equals(0));
      expect(depthOf(PVar('x')), equals(0));
    });

    test('depth of compound', () {
      final p = Predicate.and([vx(), vy()]);
      expect(depthOf(p), equals(1));
      final q = Predicate.not(p);
      expect(depthOf(q), equals(2));
    });

    test('depth of saturates beyond max', () {
      // Build a 502-deep Not chain (MAX + 2).
      Predicate p = const PBool(true);
      for (var i = 0; i < 502; i++) {
        p = PNot(p);
      }
      final d = depthOf(p);
      expect(d > maxPredicateDepth, isTrue,
          reason:
              'expected depth > maxPredicateDepth for a 502-deep tree, got $d');
    });
  });

  group('simplify', () {
    test('dedups and operands', () {
      final p = PAnd([vx(), vx(), vy(), vx()]);
      final s = p.simplify();
      expect(s, isA<PAnd>(), reason: "expected dedup'd And, got $s");
      expect((s as PAnd).parts.length, equals(2));
    });

    test('collapses ite with constant condition', () {
      var p = PIte(const PBool(true), vx(), vy());
      expect(p.simplify(), equals(vx()));
      p = PIte(const PBool(false), vx(), vy());
      expect(p.simplify(), equals(vy()));
    });
  });

  group('free vars', () {
    test('empty for constants', () {
      expect(lit(7).freeVars().isEmpty, isTrue);
      expect(const PBool(true).freeVars().isEmpty, isTrue);
    });

    test('collects from atoms', () {
      final p = PAdd([vx(), vy()]);
      expect(p.freeVars().toList(), equals(['x', 'y']));
    });

    test('excludes quantifier bound', () {
      // (forall ((x Int)) (>= x y))  →  free vars: {y} only
      final body = PGe(vx(), vy());
      final p = PForall(variable: 'x', sort: const SortInt(), body: body);
      expect(p.freeVars().toList(), equals(['y']));
    });
  });

  group('sort inference', () {
    test('int literal', () {
      final env = SortEnv();
      expect(inferSort(lit(42), env), equals(const SortInt()));
    });

    test('var from env', () {
      final env = SortEnv();
      env['x'] = const SortInt();
      expect(inferSort(vx(), env), equals(const SortInt()));
    });

    test('var unknown errors', () {
      final env = SortEnv();
      try {
        inferSort(vx(), env);
        fail('accepted unknown var');
      } on SortError catch (e) {
        expect(e is UnknownVar && e.name == 'x', isTrue);
      }
    });

    test('and of bools is bool', () {
      final env = SortEnv();
      env['a'] = const SortBool();
      env['b'] = const SortBool();
      final p = Predicate.and([const PVar('a'), const PVar('b')]);
      expect(inferSort(p, env), equals(const SortBool()));
    });

    test('and of int and bool errors', () {
      final env = SortEnv();
      env['x'] = const SortInt();
      final p = PAnd([vx(), const PBool(true)]);
      try {
        inferSort(p, env);
        fail('accepted mixed and');
      } on SortError catch (e) {
        expect(e, isA<SortMismatch>());
      }
    });

    test('comparison returns bool', () {
      final env = SortEnv();
      env['x'] = const SortInt();
      final p = PLt(vx(), lit(5));
      expect(inferSort(p, env), equals(const SortBool()));
    });

    test('eq requires matching sorts', () {
      final env = SortEnv();
      final p = PEq(lit(0), const PBool(false));
      try {
        inferSort(p, env);
        fail('accepted mismatched eq');
      } on SortError catch (e) {
        expect(e is SortMismatch && e.op == 'eq/neq', isTrue);
      }
    });

    test('quantifier extends env for body', () {
      final env = SortEnv();
      final p = PForall(
          variable: 'x', sort: const SortInt(), body: PGe(vx(), lit(0)));
      expect(inferSort(p, env), equals(const SortBool()));
    });

    test('select returns value sort', () {
      final env = SortEnv();
      env['arr'] = const SortArray(idx: SortInt(), val: SortBool());
      env['i'] = const SortInt();
      final p = PSelect(arr: const PVar('arr'), idx: const PVar('i'));
      expect(inferSort(p, env), equals(const SortBool()));
    });
  });

  group('doc examples', () {
    test('depth of bool is within max', () {
      final p = const PBool(true);
      expect(depthOf(p) <= maxPredicateDepth, isTrue);
    });
  });
}
