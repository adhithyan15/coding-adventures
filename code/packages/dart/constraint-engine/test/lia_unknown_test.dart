/// LIA `Unknown` means "not searched", never "wrong" (7 tests).
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart';
import 'package:test/test.dart';

core.Predicate v(String n) => core.PVar(n);

core.Predicate intLit(int k) => core.PInt(BigInt.from(k));

/// Check the answer's consistency with a known truth.
void consistent(SolverResult r, bool satisfiable, List<String> ints,
    bool Function(List<BigInt>) holds, String what) {
  if (r is Unsat) {
    expect(satisfiable, isFalse,
        reason: '$what: FALSE UNSAT on a satisfiable problem');
  } else if (r is Sat) {
    final vals = [for (final n in ints) r.value.get(n)!.asInt()!];
    expect(holds(vals), isTrue,
        reason: '$what: Sat model $vals violates the assertions');
  } else if (r is Unknown) {
    // Allowed.
  }
}

Engine engine(List<String> ints, List<core.Predicate> asserts) {
  final e = Engine();
  for (final n in ints) {
    e.declareVar(n, const core.SortInt());
  }
  for (final a in asserts) {
    e.assertPred(a);
  }
  return e;
}

core.Predicate cmp(core.Predicate Function(core.Predicate, core.Predicate) f,
        String v, int k) =>
    f(core.PVar(v), intLit(k));

void main() {
  test('a fully excluded sample window is unknown', () {
    // x ≥ 0 with x ≠ 0, 1, …, 1000: the search samples [0, 1000] and every
    // sampled value is excluded; the model (1001, …) lies outside.
    final a = <core.Predicate>[cmp(core.PGe.new, 'x', 0)];
    for (var k = 0; k <= 1000; k++) {
      a.add(cmp(core.PNEq.new, 'x', k));
    }
    final r = engine(['x'], a).checkSat();
    expect(r, isA<Unknown>(), reason: 'must be Unknown, got $r');
    // The same with an upper bound only, and with neither bound.
    final b = <core.Predicate>[cmp(core.PLe.new, 'x', 7)];
    for (var k = -1000; k <= 7; k++) {
      b.add(cmp(core.PNEq.new, 'x', k));
    }
    expect(engine(['x'], b).checkSat(), isA<Unknown>());
    final c = <core.Predicate>[
      for (var k = -500; k <= 500; k++) cmp(core.PNEq.new, 'x', k)
    ];
    expect(engine(['x'], c).checkSat(), isA<Unknown>());
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('a model beyond a wide box sample is unknown', () {
    // Box [0, 10^6] (far wider than the 1000-value window), the model hidden
    // behind a disjunction propagation cannot read.
    final a = [
      cmp(core.PGe.new, 'x', 0),
      cmp(core.PLe.new, 'x', 1000000),
      core.POr(
          [cmp(core.PEq.new, 'x', 777777), cmp(core.PEq.new, 'x', 888888)]),
    ];
    final r = engine(['x'], a).checkSat();
    expect(r, isA<Unknown>(), reason: 'must be Unknown, got $r');
    // And with the whole disjunction false: really UNSAT, but unprovable by
    // sampling, so Unknown (or Unsat); never Sat.
    final b = [
      cmp(core.PGe.new, 'x', 0),
      cmp(core.PLe.new, 'x', 1000000),
      core.POr([cmp(core.PEq.new, 'x', -1), cmp(core.PEq.new, 'x', -2)]),
    ];
    final r2 = engine(['x'], b).checkSat();
    expect(!r2.isSat(), isTrue, reason: '$r2');
  });

  test('an exhausted budget is unknown not unsat', () {
    // Three variables boxed in [0, 1000] each: 10^9 combinations, far beyond
    // the 2·10^6-call budget. The tactic may find the model (149 or 150 in
    // every variable) or give up; it must not call it UNSAT.
    core.Predicate pick(String v) =>
        core.POr([cmp(core.PEq.new, v, 149), cmp(core.PEq.new, v, 150)]);
    final a = <core.Predicate>[];
    for (final v in ['x', 'y', 'z']) {
      a.add(cmp(core.PGe.new, v, 0));
      a.add(cmp(core.PLe.new, v, 1000));
      a.add(pick(v));
    }
    final r = engine(['x', 'y', 'z'], a).checkSat();
    bool holds(List<BigInt> v) =>
        v.every((x) => x == BigInt.from(149) || x == BigInt.from(150));
    consistent(r, true, ['x', 'y', 'z'], holds, 'three boxed disjunctions');

    // Really unsatisfiable (no value is 149 or 150 AND below 100): the
    // search cannot prove it within budget either.
    final b = <core.Predicate>[];
    for (final v in ['x', 'y', 'z']) {
      b.add(cmp(core.PGe.new, v, 0));
      b.add(cmp(core.PLe.new, v, 1000));
      b.add(core.POr([cmp(core.PEq.new, v, -1), cmp(core.PEq.new, v, -2)]));
    }
    final r2 = engine(['x', 'y', 'z'], b).checkSat();
    expect(!r2.isSat(), isTrue,
        reason: 'an unsatisfiable problem must never get a model: $r2');
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('unevaluable and overflowing terms are unknown not unsat', () {
    // 2^100 · x + 2^100 · x overflows i128 when x is large; the search must
    // read "cannot evaluate" as Unknown, not as a failed constraint.
    final big = BigInt.one << 100;
    final a = [
      cmp(core.PGe.new, 'x', 0),
      cmp(core.PLe.new, 'x', 3),
      core.POr([
        core.PEq(
            core.PMul(coef: big, term: v('x')), core.PInt(big * BigInt.two)),
        cmp(core.PEq.new, 'x', 99),
      ]),
    ];
    final r = engine(['x'], a).checkSat();
    // Satisfiable at x = 2.
    consistent(
        r, true, ['x'], (vals) => vals[0] == BigInt.two, 'scaled equality');
    // A product that overflows for every candidate: no model can be
    // verified, so never Unsat.
    final huge = ((BigInt.one << 127) - BigInt.one) ~/ BigInt.two;
    final c = [
      cmp(core.PGe.new, 'x', 2),
      cmp(core.PLe.new, 'x', 9),
      core.POr([
        core.PEq(core.PMul(coef: huge, term: v('x')), core.PInt(BigInt.zero)),
        cmp(core.PEq.new, 'x', 3),
      ]),
    ];
    final r2 = engine(['x'], c).checkSat();
    // x = 3 satisfies the second disjunct (the first is unevaluable there).
    expect(!r2.isUnsat(), isTrue,
        reason: 'false UNSAT on a satisfiable problem: $r2');
  });

  test('a failed branch leaves no stale assignment', () {
    // x ∈ [0, 3], y ∈ [0, 3]; the constraint set rejects every y for x = 0
    // and x = 1, and accepts (2, 3). A stale value of y left behind by the
    // failed x = 0 branch would make a later branch judge constraints ground
    // under the wrong y and answer Unsat.
    final a = [
      cmp(core.PGe.new, 'x', 0),
      cmp(core.PLe.new, 'x', 3),
      cmp(core.PGe.new, 'y', 0),
      cmp(core.PLe.new, 'y', 3),
      core.POr([
        core.PAnd([cmp(core.PEq.new, 'x', 2), cmp(core.PEq.new, 'y', 3)]),
        core.PAnd([cmp(core.PEq.new, 'x', 7), cmp(core.PEq.new, 'y', 7)]),
      ]),
    ];
    final r = engine(['x', 'y'], a).checkSat();
    bool holds(List<BigInt> vals) =>
        vals[0] == BigInt.two && vals[1] == BigInt.from(3);
    consistent(r, true, ['x', 'y'], holds, 'stale assignment');
    expect(r.isSat(), isTrue,
        reason:
            'a boxed two-variable problem is within budget and must be decided: $r');
  });

  test('random unbounded problems never contradict the truth', () {
    // Random one- and two-variable problems with no box, whose truth is
    // decided over a window much wider than the sampled one for UNSAT claims
    // (a real proof has no model anywhere) and by evaluating the model for
    // SAT claims.
    var state = -4539648215293340040; // 0xC0FFEE0012345678
    int next(int n) {
      state ^= state << 13;
      state ^= state >>> 7;
      state ^= state << 17;
      final s = state;
      if (s >= 0) {
        return s % n;
      }
      final p32 = (1 << 32) % n;
      return ((p32 * p32) % n + s) % n;
    }

    var sat = 0, unsat = 0, unknown = 0;
    for (var round = 0; round < 200; round++) {
      final asserts = <core.Predicate>[];
      for (var i = 0, n = 1 + next(3); i < n; i++) {
        final c1 = BigInt.from(next(9)) - BigInt.from(4);
        final c2 = BigInt.from(next(9)) - BigInt.from(4);
        final k = BigInt.from(next(61)) - BigInt.from(30);
        final lhs = core.PAdd([
          core.PMul(coef: c1, term: v('x')),
          core.PMul(coef: c2, term: v('y')),
        ]);
        final kk = core.PInt(k);
        asserts.add(switch (next(7)) {
          0 => core.PLe(lhs, kk),
          1 => core.PLt(lhs, kk),
          2 => core.PGe(lhs, kk),
          3 => core.PGt(lhs, kk),
          4 => core.PEq(lhs, kk),
          5 => core.PNEq(lhs, kk),
          _ => core.POr([
              core.PEq(lhs, kk),
              core.PGt(lhs, core.PInt(k + BigInt.from(5))),
            ]),
        });
      }
      bool all(BigInt x, BigInt y) => asserts.every((p) => _holds(p, x, y));
      final r = engine(['x', 'y'], asserts).checkSat();
      if (r is Sat) {
        final x = r.value.get('x')!.asInt()!;
        final y = r.value.get('y')!.asInt()!;
        expect(all(x, y), isTrue,
            reason: 'round $round: model ($x, $y) violates $asserts');
        sat += 1;
      } else if (r is Unsat) {
        for (var x = -150; x <= 150; x++) {
          for (var y = -150; y <= 150; y++) {
            expect(all(BigInt.from(x), BigInt.from(y)), isFalse,
                reason:
                    'round $round: FALSE UNSAT, ($x, $y) satisfies $asserts');
          }
        }
        unsat += 1;
      } else if (r is Unknown) {
        unknown += 1;
      }
    }
    // ignore: avoid_print
    print('unbounded random: sat=$sat unsat=$unsat unknown=$unknown');
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('bit vectors mixed with ints are unknown', () {
    // VER10 §5: a BitVec next to an Int has no combined theory.
    final e = Engine();
    e.declareVar('x', const core.SortInt());
    e.declareVar('v', const core.SortBitVec(4));
    e.assertPred(cmp(core.PGe.new, 'x', 0));
    e.assertPred(core.PEq(v('v'), v('v')));
    final r = e.checkSat();
    expect(r, isA<Unknown>(), reason: '$r');
  });
}

/// Evaluate a linear atom produced by the generator above on `(x, y)`.
bool _holds(core.Predicate p, BigInt x, BigInt y) {
  BigInt num(core.Predicate q) {
    if (q is core.PInt) {
      return q.value;
    }
    if (q is core.PVar) {
      return q.name == 'x' ? x : y;
    }
    if (q is core.PAdd) {
      var s = BigInt.zero;
      for (final r in q.parts) {
        s += num(r);
      }
      return s;
    }
    if (q is core.PMul) {
      return q.coef * num(q.term);
    }
    throw StateError('unexpected $q');
  }

  if (p is core.PLe) {
    return num(p.a) <= num(p.b);
  }
  if (p is core.PLt) {
    return num(p.a) < num(p.b);
  }
  if (p is core.PGe) {
    return num(p.a) >= num(p.b);
  }
  if (p is core.PGt) {
    return num(p.a) > num(p.b);
  }
  if (p is core.PEq) {
    return num(p.a) == num(p.b);
  }
  if (p is core.PNEq) {
    return num(p.a) != num(p.b);
  }
  if (p is core.POr) {
    return p.parts.any((q) => _holds(q, x, y));
  }
  throw StateError('unexpected $p');
}
