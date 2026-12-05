/// Port of the reference `constraint-engine` LIA suite (20
/// tests).
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart';
import 'package:test/test.dart';

final BigInt _minI128 = -(BigInt.one << 127);
final BigInt _maxI128 = (BigInt.one << 127) - BigInt.one;

core.Predicate vi(String name) => core.PVar(name);
core.Predicate lit(BigInt n) => core.PInt(n);
core.Predicate litInt(int n) => core.PInt(BigInt.from(n));

/// Helper: assert SAT and return the model.
Model satModel(List<core.Predicate> assertions, List<String> intVars) {
  final r = LiaTactic.solve(assertions, intVars, []);
  if (r is Sat) {
    return r.value;
  }
  fail('expected SAT, got $r');
}

/// Helper: assert UNSAT.
void assertUnsat(List<core.Predicate> assertions, List<String> intVars) {
  final r = LiaTactic.solve(assertions, intVars, []);
  expect(r.isUnsat(), isTrue, reason: 'expected UNSAT, got $r');
}

SolverResult solve(List<core.Predicate> assertions, List<String> ints) =>
    LiaTactic.solve(assertions, ints, []);

core.Predicate cmp(core.Predicate Function(core.Predicate, core.Predicate) f,
        String v, BigInt k) =>
    f(vi(v), lit(k));

void main() {
  core.Predicate ge(String v, int k) => core.PGe(vi(v), litInt(k));
  core.Predicate le(String v, int k) => core.PLe(vi(v), litInt(k));
  core.Predicate eq(String v, int k) => core.PEq(vi(v), litInt(k));

  group('single variable', () {
    test('single var sat range', () {
      // x ≥ 0 ∧ x ≤ 100
      final r = satModel([ge('x', 0), le('x', 100)], ['x']);
      final x = r.get('x')!.asInt()!;
      expect(x >= BigInt.zero && x <= BigInt.from(100), isTrue);
    });

    test('single var equality', () {
      // x = 42
      final r = satModel([eq('x', 42)], ['x']);
      expect(r.get('x')!.asInt()!, equals(BigInt.from(42)));
    });

    test('single var tight range unsat', () {
      // x ≥ 10 ∧ x ≤ 5
      assertUnsat([ge('x', 10), le('x', 5)], ['x']);
    });

    test('single var strict lt integer gap unsat', () {
      // x > 5 ∧ x < 6 → no integer solution
      assertUnsat([
        core.PGt(vi('x'), litInt(5)),
        core.PLt(vi('x'), litInt(6)),
      ], [
        'x'
      ]);
    });

    test('single var disequality sat', () {
      // x ≠ 0 (lower bound default 0 → try 1)
      final r = LiaTactic.solve([core.PNEq(vi('x'), litInt(0))], ['x'], []);
      expect(r.isSat(), isTrue, reason: 'expected SAT, got $r');
    });

    test('empty constraints sat', () {
      final r = satModel([], ['x']);
      // Any value for x is fine.
      expect(r.get('x'), isNotNull);
    });
  });

  group('two variables', () {
    test('two var both bounded', () {
      // 0 ≤ x ≤ 10 ∧ 0 ≤ y ≤ 10 ∧ x + y ≤ 15
      final r = satModel([
        ge('x', 0),
        le('x', 10),
        ge('y', 0),
        le('y', 10),
        core.PLe(core.PAdd([vi('x'), vi('y')]), litInt(15)),
      ], [
        'x',
        'y'
      ]);
      final x = r.get('x')!.asInt()!;
      final y = r.get('y')!.asInt()!;
      expect(
          x >= BigInt.zero &&
              x <= BigInt.from(10) &&
              y >= BigInt.zero &&
              y <= BigInt.from(10) &&
              x + y <= BigInt.from(15),
          isTrue);
    });

    test('two var mutual exclusion unsat', () {
      // x > 5 ∧ y > 5 ∧ x + y < 10
      assertUnsat([
        core.PGt(vi('x'), litInt(5)),
        core.PGt(vi('y'), litInt(5)),
        core.PLt(core.PAdd([vi('x'), vi('y')]), litInt(10)),
      ], [
        'x',
        'y'
      ]);
    });
  });

  group('soundness contract', () {
    test('equalities that conflict are proofs', () {
      core.Predicate eqK(int k) => core.PEq(vi('x'), litInt(k));
      assertUnsat([eqK(1), eqK(2)], ['x']);
      assertUnsat([eqK(5), ge('x', 10)], ['x']);
      assertUnsat([eqK(5), le('x', 1)], ['x']);
      assertUnsat([eqK(5), core.PNEq(vi('x'), litInt(5))], ['x']);
      assertUnsat([ge('x', 3), le('x', 2)], ['x']);
    });

    test('exclusions prove only when the range is complete', () {
      // x ∈ [0, 1], x ≠ 0, x ≠ 1: every value excluded, a proof.
      final boxed = [
        ge('x', 0),
        le('x', 1),
        core.PNEq(vi('x'), litInt(0)),
        core.PNEq(vi('x'), litInt(1)),
      ];
      assertUnsat(boxed, ['x']);
      // Unbounded x with the whole sample window excluded: Unknown.
      final window = <core.Predicate>[
        for (var k = -500; k <= 500; k++) core.PNEq(vi('x'), litInt(k))
      ];
      expect(solve(window, ['x']), isA<Unknown>());
    });

    test('samples that fail are unknown not unsat', () {
      // A wide box with the model behind a disjunction (which
      // propagation does not read): only [0, 1000] is sampled, the
      // model 3000 lies beyond.
      final a = [
        ge('x', 0),
        le('x', 5000),
        core.POr([eq('x', 3000), eq('x', 4000)]),
      ];
      expect(solve(a, ['x']), isA<Unknown>());
      // The same with a linear equality is decided exactly:
      // propagation turns 3x = 9000 into x ∈ [3000, 3000].
      final b = [
        ge('x', 0),
        le('x', 5000),
        core.PEq(core.PMul(coef: BigInt.from(3), term: vi('x')), litInt(9000)),
      ];
      expect(satModel(b, ['x']).get('x')!.asInt()!, equals(BigInt.from(3000)));
      // Only an upper bound: the sample ends at it, so negatives are
      // found.
      final r = solve([core.PLt(vi('x'), litInt(-3))], ['x']);
      expect(r.model()!.get('x')!.asInt()! < BigInt.from(-3), isTrue);
    });

    test('bounds at the i128 edge are exact', () {
      // x < MIN and x > MAX have no integer solutions; MIN − 1 does
      // not exist.
      assertUnsat([core.PLt(vi('x'), lit(_minI128))], ['x']);
      assertUnsat([core.PGt(vi('x'), lit(_maxI128))], ['x']);
      assertUnsat([core.PLt(lit(_maxI128), vi('x'))], ['x']);
      assertUnsat([core.PGt(lit(_minI128), vi('x'))], ['x']);
    });

    test('what cannot be evaluated is unknown', () {
      // Called directly (no engine guard): an uninterpreted term.
      core.Predicate f(List<core.Predicate> args) =>
          core.PApply(f: 'f', args: args);
      final ground = core.PEq(f([]), litInt(1));
      expect(solve([ground], ['x']), isA<Unknown>());
      final overX = core.PEq(f([vi('x')]), litInt(1));
      expect(solve([ge('x', 0), le('x', 2), overX], ['x']), isA<Unknown>());
      // `true` constrains nothing.
      expect(
          solve([const core.PBool(true), ge('x', 4)], ['x']).isSat(), isTrue);
    });

    test('a failed equality branch leaves no stale value', () {
      // x ∈ [0,1], y ∈ [0,0], z = x + 10, x + z > 10. Model: x=1,
      // y=0, z=11.
      final zEq = core.PEq(vi('z'), core.PAdd([vi('x'), litInt(10)]));
      final sumGt = core.PGt(core.PAdd([vi('x'), vi('z')]), litInt(10));
      final a = [
        ge('x', 0),
        le('x', 1),
        ge('y', 0),
        le('y', 0),
        zEq,
        sumGt,
      ];
      final m = satModel(a, ['x', 'y', 'z']);
      expect(m.get('z')!.asInt()!, equals(BigInt.from(11)));
    });

    test('propagation on wide sums is cheap and capped', () {
      // One 3000-term sum and a cycle that tightens a bound every
      // round: must finish quickly (linear per atom, capped overall)
      // and stay sound.
      final names = [for (var i = 0; i < 3000; i++) 'v$i'];
      final sum = core.PAdd([for (final n in names) vi(n)]);
      final a = [
        core.PLe(sum, litInt(0)),
        ge('a', 0),
        core.PLt(vi('a'), vi('b')),
        core.PLt(vi('b'), vi('a')),
      ];
      final ints = {...names, 'a', 'b'};
      final sw = Stopwatch()..start();
      final r = propagateIntervals(a, ints);
      sw.stop();
      expect(sw.elapsed.inSeconds < 10, isTrue,
          reason: 'propagation took ${sw.elapsed}');
      expect(r is PropagatedBounds || r is PropagatedContradiction, isTrue);
    });

    test('propagation helpers', () {
      expect(floorDiv(BigInt.from(7), BigInt.two), equals(BigInt.from(3)));
      expect(floorDiv(BigInt.from(-7), BigInt.two), equals(BigInt.from(-4)));
      expect(
          floorDiv(BigInt.from(7), BigInt.from(-2)), equals(BigInt.from(-4)));
      expect(ceilDiv(BigInt.from(7), BigInt.two), equals(BigInt.from(4)));
      expect(ceilDiv(BigInt.from(-7), BigInt.two), equals(BigInt.from(-3)));
      expect(ceilDiv(BigInt.from(-7), BigInt.from(-2)), equals(BigInt.from(4)));
      expect(floorDiv(_minI128, BigInt.from(-1)), isNull);
      final ints = {'x', 'y'};
      // Non-linear and unknown variables contribute nothing.
      expect(linearize(vi('z'), ints), isNull);
      expect(
          linearize(core.PMul(coef: _maxI128, term: litInt(2)), ints), isNull);
      expect(atomsLeZero(core.POr([]), ints), isEmpty);
      expect(
          atomsLeZero(core.PNot(core.PEq(vi('x'), litInt(1))), ints), isEmpty);
      expect(atomsLeZero(core.PEq(vi('x'), litInt(1)), ints).length, equals(2));
      // Negated comparisons are bounds: ¬(x ≤ 3) ∧ ¬(x > 5) boxes x
      // to [4, 5].
      final r = solve([
        core.PNot(core.PLe(vi('x'), litInt(3))),
        core.PNot(core.PGt(vi('x'), litInt(5))),
        core.PNEq(vi('x'), litInt(4)),
        core.PNEq(vi('x'), litInt(5)),
      ], [
        'x'
      ]);
      expect(r.isUnsat(), isTrue, reason: '$r');
      // Coefficients other than ±1 round correctly: 2x ≤ 7 ∧ 2x ≥ 7
      // has no integer x.
      core.Predicate twoX() => core.PMul(coef: BigInt.two, term: vi('x'));
      assertUnsat(
          [core.PLe(twoX(), litInt(7)), core.PGe(twoX(), litInt(7))], ['x']);
    });
  });

  group('coefficient scaling', () {
    test('scaled variable sat', () {
      // 2·x ≤ 10  →  x ≤ 5
      final r = satModel(
          [core.PLe(core.PMul(coef: BigInt.two, term: vi('x')), litInt(10))],
          ['x']);
      // The model should satisfy 2*x ≤ 10.
      final x = r.get('x')!.asInt()!;
      expect(BigInt.two * x <= BigInt.from(10), isTrue,
          reason: 'expected 2*x <= 10, got x=$x');
    });
  });

  group('boolean variables', () {
    test('bool var sat', () {
      // b = true → 0 or 1
      final r = LiaTactic.solve([const core.PBool(true)], [], ['b']);
      expect(r.isSat(), isTrue);
    });
  });

  group('mentions var helper', () {
    test('mentions var basics', () {
      expect(mentionsVar(vi('x'), 'x'), isTrue);
      expect(mentionsVar(vi('y'), 'x'), isFalse);
      expect(mentionsVar(core.PAdd([vi('x'), vi('y')]), 'x'), isTrue);
      expect(mentionsVar(litInt(42), 'x'), isFalse);
    });
  });

  group('eval as const helper', () {
    test('eval as const basics', () {
      final a = {'x': BigInt.from(3)};
      expect(evalAsConst(litInt(5), a), equals(BigInt.from(5)));
      expect(evalAsConst(vi('x'), a), equals(BigInt.from(3)));
      expect(evalAsConst(core.PAdd([vi('x'), litInt(2)]), a),
          equals(BigInt.from(5)));
      expect(evalAsConst(vi('y'), a), isNull);
    });
  });
}
