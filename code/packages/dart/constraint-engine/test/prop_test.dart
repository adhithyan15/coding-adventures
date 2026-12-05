/// Property tests for `coding_adventures_constraint_engine`,
/// using the in-lane `pbt` package: engine determinism, SAT/LIA vs
/// brute force, model validity, and certified BV identities — all
/// with fixed seeds.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<core.Predicate> _boolPred(int depth, List<String> names) {
  Gen<core.Predicate> atom() => Gen.oneOf([
        Gen.boolean().map(core.PBool.new),
        Gen.integer(BigInt.zero, BigInt.from(names.length - 1))
            .map((i) => core.PVar(names[i.toInt()])),
      ]);
  if (depth <= 0) {
    return atom();
  }
  final sub = _boolPred(depth - 1, names);
  return Gen.oneOf([
    atom(),
    Gen.list(0, 3, sub).map(core.Predicate.and),
    Gen.list(0, 3, sub).map(core.Predicate.or),
    sub.map(core.Predicate.not),
    Gen.tuple2(sub, sub).map((t) => core.PImplies(t.$1, t.$2)),
    Gen.tuple2(sub, sub).map((t) => core.PIff(t.$1, t.$2)),
  ]);
}

Gen<core.Predicate> _intAtom(List<String> names) {
  Gen<core.Predicate> term() => Gen.oneOf([
        Gen.integer(BigInt.from(-9), BigInt.from(9)).map((i) => core.PInt(i)),
        Gen.integer(BigInt.zero, BigInt.from(names.length - 1))
            .map((i) => core.PVar(names[i.toInt()])),
        Gen.tuple2(Gen.integer(BigInt.from(-3), BigInt.from(3)),
                Gen.integer(BigInt.zero, BigInt.from(names.length - 1)))
            .map((t) =>
                core.PMul(coef: t.$1, term: core.PVar(names[t.$2.toInt()]))),
      ]);
  return Gen.tuple2(term(), term()).map((t) {
    final ops = [
      core.PLe(t.$1, t.$2),
      core.PLt(t.$1, t.$2),
      core.PGe(t.$1, t.$2),
      core.PGt(t.$1, t.$2),
      core.PEq(t.$1, t.$2),
      core.PNEq(t.$1, t.$2),
    ];
    return ops[(t.$1.hashCode ^ t.$2.hashCode) % ops.length];
  });
}

Engine _boolEngine(List<String> names, List<core.Predicate> asserts) {
  final e = Engine();
  for (final n in names) {
    e.declareVar(n, const core.SortBool());
  }
  for (final a in asserts) {
    e.assertPred(a);
  }
  return e;
}

bool _bruteBool(List<core.Predicate> asserts, List<String> names) {
  final n = names.length;
  for (var bits = 0; bits < (1 << n); bits++) {
    final m = Model();
    for (var i = 0; i < n; i++) {
      m.insert(names[i], ValueBool(bits >> i & 1 == 1));
    }
    if (asserts.every((a) => evalBool(a, m))) {
      return true;
    }
  }
  return false;
}

void main() {
  group('properties', () {
    test('engine is deterministic', () {
      final gen = Gen.tuple2(Gen.integer(BigInt.zero, BigInt.one),
          Gen.list(0, 5, _boolPred(3, ['a', 'b', 'c'])));
      _check(
        'determinism',
        checkProperty<(BigInt, List<core.Predicate>)>(
          BigInt.from(3001),
          PbtOptions(numTests: 150, seed: BigInt.from(3001)),
          (rng) => gen.sample(rng),
          (input) {
            final names = ['a', 'b', 'c'];
            SolverResult run() => _boolEngine(names, input.$2).checkSat();
            final r1 = run();
            final r2 = run();
            if (r1.runtimeType != r2.runtimeType) {
              return false;
            }
            if (r1 is Sat && r2 is Sat) {
              for (final n in names) {
                if (r1.value.get(n) != r2.value.get(n)) {
                  return false;
                }
              }
            }
            if (r1 is Unknown && r2 is Unknown) {
              return r1.reason == r2.reason;
            }
            return true;
          },
        ),
      );
    });

    test('sat tactic matches brute force, models verify', () {
      final gen = Gen.list(0, 5, _boolPred(3, ['a', 'b', 'c']));
      _check(
        'sat vs brute force',
        checkProperty<List<core.Predicate>>(
          BigInt.from(3002),
          PbtOptions(numTests: 200, seed: BigInt.from(3002)),
          (rng) => gen.sample(rng),
          (asserts) {
            const names = ['a', 'b', 'c'];
            final expected = _bruteBool(asserts, names);
            final r = _boolEngine(names, asserts).checkSat();
            if (r is Sat) {
              return expected && asserts.every((a) => evalBool(a, r.value));
            }
            if (r is Unsat) {
              return !expected;
            }
            return false; // small Bool problems always decide
          },
        ),
      );
    });

    test('lia boxed matches brute force', () {
      final gen = Gen.tuple2(Gen.integer(BigInt.from(1), BigInt.from(6)),
          Gen.list(0, 4, _intAtom(['x', 'y'])));
      _check(
        'lia vs brute force',
        checkProperty<(BigInt, List<core.Predicate>)>(
          BigInt.from(3003),
          PbtOptions(numTests: 200, seed: BigInt.from(3003)),
          (rng) => gen.sample(rng),
          (input) {
            final b = input.$1.toInt();
            final box = [
              core.PGe(core.PVar('x'), core.PInt(BigInt.from(-b))),
              core.PLe(core.PVar('x'), core.PInt(BigInt.from(b))),
              core.PGe(core.PVar('y'), core.PInt(BigInt.from(-b))),
              core.PLe(core.PVar('y'), core.PInt(BigInt.from(b))),
            ];
            final asserts = [...box, ...input.$2];
            bool expected = false;
            outer:
            for (var x = -b; x <= b; x++) {
              for (var y = -b; y <= b; y++) {
                final m = Model();
                m.insert('x', ValueInt(BigInt.from(x)));
                m.insert('y', ValueInt(BigInt.from(y)));
                if (asserts.every((a) => evalBool(a, m))) {
                  expected = true;
                  break outer;
                }
              }
            }
            final e = Engine();
            e.declareVar('x', const core.SortInt());
            e.declareVar('y', const core.SortInt());
            for (final a in asserts) {
              e.assertPred(a);
            }
            final r = e.checkSat();
            if (r is Sat) {
              return asserts.every((a) => evalBool(a, r.value));
            }
            if (r is Unsat) {
              return !expected;
            }
            // Unknown is allowed only if the box is not the whole
            // story (it always is here, so Unknown fails the prop).
            return false;
          },
        ),
      );
    });

    test('sat models always verify', () {
      final gen = Gen.list(0, 6, _boolPred(4, ['a', 'b', 'c', 'd']));
      _check(
        'model validity',
        checkProperty<List<core.Predicate>>(
          BigInt.from(3004),
          PbtOptions(numTests: 200, seed: BigInt.from(3004)),
          (rng) => gen.sample(rng),
          (asserts) {
            const names = ['a', 'b', 'c', 'd'];
            final r = _boolEngine(names, asserts).checkSat();
            if (r is Sat) {
              return asserts.every((a) => evalBool(a, r.value));
            }
            return true;
          },
        ),
      );
    });

    test('bv identities hold through the engine', () {
      final gen = Gen.integer(BigInt.one, BigInt.from(8));
      _check(
        'bv identities',
        checkProperty<BigInt>(
          BigInt.from(3005),
          PbtOptions(numTests: 30, seed: BigInt.from(3005)),
          (rng) => gen.sample(rng),
          (w) {
            final width = w.toInt();
            core.Predicate v(String n) => core.PVar(n);
            core.Predicate app(String f, List<core.Predicate> a) =>
                core.PApply(f: f, args: a);
            final e = Engine();
            e.declareVar('a', core.SortBitVec(width));
            e.declareVar('b', core.SortBitVec(width));
            // Commutativity miters must be UNSAT.
            for (final op in ['bvadd', 'bvmul', 'bvand']) {
              e.resetAssertions();
              e.assertPred(core.PNEq(
                  app(op, [v('a'), v('b')]), app(op, [v('b'), v('a')])));
              if (e.checkSat() is! Unsat) {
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
