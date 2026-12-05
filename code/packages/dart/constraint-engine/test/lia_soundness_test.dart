/// The LIA tactic never answers wrongly (5 tests).
///
/// Held against brute force on random boxed/unboxed problems, the
/// security review's false-UNSAT inputs, propagation proofs, and
/// equality-pinned variables.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart';
import 'package:test/test.dart';

import 'lia_oracle.dart';

core.Predicate b(core.Predicate p) => p;

core.Predicate v(String n) => core.PVar(n);

void main() {
  test('boxed problems are never answered wrongly', () {
    var sat = 0, unsat = 0, unknown = 0;
    for (var seed = 1; seed <= 3; seed++) {
      final rng = Rng(0x00B0C5ED00000000 + seed);
      for (var round = 0; round < 400; round++) {
        final asserts = theBox();
        final n = 1 + rng.below(3);
        for (var i = 0; i < n; i++) {
          asserts.add(boolTerm(rng, 3));
        }
        var truth = false;
        for (var x = -20; x <= 20 && !truth; x++) {
          for (var y = -20; y <= 20 && !truth; y++) {
            for (final p in [false, true]) {
              for (final q in [false, true]) {
                if (holds(asserts, BigInt.from(x), BigInt.from(y), p, q)) {
                  truth = true;
                }
              }
            }
          }
        }
        final r = engine(asserts).checkSat();
        if (r is Sat) {
          BigInt gi(String n) => r.value.get(n)!.asInt()!;
          bool gb(String n) => r.value.get(n)!.asBool()!;
          expect(holds(asserts, gi('x'), gi('y'), gb('p'), gb('q')), isTrue,
              reason: 'seed $seed round $round: Sat model violates $asserts');
          sat += 1;
        } else if (r is Unsat) {
          expect(truth, isFalse,
              reason: 'seed $seed round $round: false UNSAT for $asserts');
          unsat += 1;
        } else if (r is Unknown) {
          unknown += 1;
        }
      }
    }
    // ignore: avoid_print
    print('boxed: sat=$sat unsat=$unsat unknown=$unknown');
    // The box makes the search exhaustive, so most problems get
    // decided.
    expect(sat > 300 && unsat > 100, isTrue,
        reason: 'sat=$sat unsat=$unsat unknown=$unknown');
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('unboxed problems are never answered wrongly', () {
    // Without the box nothing bounds the search; every Unsat must
    // still be right. Truth is checked over a wide window: an Unsat
    // must have no model there (a real proof has none anywhere).
    final rng = Rng(0x00000B0FF0C50001);
    for (var round = 0; round < 100; round++) {
      final asserts = <core.Predicate>[];
      final n = 1 + rng.below(3);
      for (var i = 0; i < n; i++) {
        asserts.add(boolTerm(rng, 3));
      }
      final r = engine(asserts).checkSat();
      if (r is Sat) {
        BigInt gi(String n) => r.value.get(n)!.asInt()!;
        bool gb(String n) => r.value.get(n)!.asBool()!;
        expect(holds(asserts, gi('x'), gi('y'), gb('p'), gb('q')), isTrue,
            reason: 'round $round: $asserts');
      } else if (r is Unsat) {
        var found = false;
        for (var x = -40; x <= 40 && !found; x++) {
          for (var y = -40; y <= 40 && !found; y++) {
            for (final p in [false, true]) {
              for (final q in [false, true]) {
                if (holds(asserts, BigInt.from(x), BigInt.from(y), p, q)) {
                  found = true;
                }
              }
            }
          }
        }
        expect(found, isFalse,
            reason: 'round $round: false UNSAT for $asserts');
      } else if (r is Unknown) {
        // Allowed.
      }
    }
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('review inputs are not unsat', () {
    core.Predicate n() => v('x');
    core.Predicate intLit(int k) => core.PInt(BigInt.from(k));
    final cases = [
      [core.PLt(n(), intLit(0))],
      [core.PNot(core.PGe(n(), intLit(0)))],
      [core.PEq(core.PMul(coef: BigInt.two, term: n()), intLit(-4))],
      [core.PEq(core.PMul(coef: BigInt.two, term: n()), intLit(4000))],
      [
        core.PGt(core.PAdd([v('x'), v('x')]), intLit(2500))
      ],
      [
        core.POr([core.PEq(n(), intLit(-3)), core.PEq(n(), intLit(2000))])
      ],
      [
        core.PAnd([
          core.PGe(n(), intLit(0)),
          core.PLe(n(), intLit(5000)),
          core.PEq(core.PMul(coef: BigInt.from(3), term: n()), intLit(9000)),
        ])
      ],
      [
        core.PAnd([core.PGe(n(), intLit(-20)), core.PLe(n(), intLit(20))]),
        core.PEq(intLit(6), core.PMul(coef: BigInt.from(-2), term: n())),
      ],
    ];
    for (var i = 0; i < cases.length; i++) {
      final asserts = cases[i];
      final r = engine(asserts).checkSat();
      expect(!r.isUnsat(), isTrue, reason: 'case $i: false UNSAT for $asserts');
      if (r is Sat) {
        final x = r.value.get('x')!.asInt()!;
        expect(holds(asserts, x, BigInt.zero, false, false), isTrue,
            reason: 'case $i');
      }
    }
    // The boxed and small cases are decided, not just "not wrong".
    expect(engine(cases[0]).checkSat().isSat(), isTrue);
    expect(engine(cases[2]).checkSat().isSat(), isTrue);
    expect(engine(cases[7]).checkSat().isSat(), isTrue);
  });

  test('propagation proves what enumeration cannot', () {
    core.Predicate intLit(int k) => core.PInt(BigInt.from(k));
    // x > 5 ∧ y > 5 ∧ x + y < 10: no single variable is boxed.
    final a = [
      core.PGt(v('x'), intLit(5)),
      core.PGt(v('y'), intLit(5)),
      core.PLt(core.PAdd([v('x'), v('y')]), intLit(10)),
    ];
    expect(engine(a).checkSat().isUnsat(), isTrue);
    // x = y + 3 ∧ y ≥ 0 ∧ x ≤ 2 (bounds flow through an equality).
    final b = [
      core.PEq(v('x'), core.PAdd([v('y'), core.PInt(BigInt.from(3))])),
      core.PGe(v('y'), intLit(0)),
      core.PLe(v('x'), intLit(2)),
    ];
    expect(engine(b).checkSat().isUnsat(), isTrue);
    // ¬(x < 0) ∧ ¬(x ≥ 10) ∧ x ≠ 0..9 written as a range violation.
    final c = [
      core.PNot(core.PLt(v('x'), intLit(0))),
      core.PNot(core.PGe(v('x'), intLit(10))),
      core.PNot(core.PAnd([
        core.PGe(v('x'), intLit(0)),
        core.PLt(v('x'), intLit(10)),
      ])),
    ];
    expect(engine(c).checkSat().isUnsat(), isTrue);
    // A cycle that only tightens by one per round: stopping is
    // sound.
    final d = [
      core.PLt(v('x'), v('y')),
      core.PLt(v('y'), v('x')),
    ];
    expect(!engine(d).checkSat().isSat(), isTrue);
  });

  test('equality pinned variables are never answered wrongly', () {
    const names = ['x', 'y', 'z'];
    BigInt? ev3(core.Predicate p, List<BigInt> v) {
      if (p is core.PInt) {
        return p.value;
      }
      if (p is core.PVar) {
        final i = names.indexOf(p.name);
        return i < 0 ? null : v[i];
      }
      if (p is core.PAdd) {
        var sum = BigInt.zero;
        for (final q in p.parts) {
          final e = ev3(q, v);
          if (e == null) {
            return null;
          }
          sum += e;
        }
        return sum;
      }
      if (p is core.PSub) {
        final a = ev3(p.a, v);
        final b = ev3(p.b, v);
        return a == null || b == null ? null : a - b;
      }
      if (p is core.PMul) {
        final t = ev3(p.term, v);
        return t == null ? null : p.coef * t;
      }
      return null;
    }

    bool? eval3(core.Predicate p, List<BigInt> v) {
      if (p is core.PLe) {
        final a = ev3(p.a, v), b = ev3(p.b, v);
        return a == null || b == null ? null : a <= b;
      }
      if (p is core.PLt) {
        final a = ev3(p.a, v), b = ev3(p.b, v);
        return a == null || b == null ? null : a < b;
      }
      if (p is core.PGe) {
        final a = ev3(p.a, v), b = ev3(p.b, v);
        return a == null || b == null ? null : a >= b;
      }
      if (p is core.PGt) {
        final a = ev3(p.a, v), b = ev3(p.b, v);
        return a == null || b == null ? null : a > b;
      }
      if (p is core.PEq) {
        final a = ev3(p.a, v), b = ev3(p.b, v);
        return a == null || b == null ? null : a == b;
      }
      if (p is core.PNEq) {
        final a = ev3(p.a, v), b = ev3(p.b, v);
        return a == null || b == null ? null : a != b;
      }
      return null;
    }

    var unsat = 0, sat = 0;
    for (var seed = 1; seed <= 3; seed++) {
      final rng = Rng(0x0000E0A117E50000 + seed);
      for (var round = 0; round < 1500; round++) {
        final asserts = <core.Predicate>[];
        for (final n in names) {
          asserts.add(core.PGe(v(n), core.PInt(BigInt.from(-6))));
          asserts.add(core.PLe(v(n), core.PInt(BigInt.from(6))));
        }
        core.Predicate leaf() {
          switch (rng.below(4)) {
            case 0:
              return core.PInt(BigInt.from(rng.below(13)) - BigInt.from(6));
            case 1:
              return v(names[0]);
            case 2:
              return v(names[1]);
            default:
              return v(names[2]);
          }
        }

        core.Predicate term() {
          switch (rng.below(4)) {
            case 0:
              return core.PAdd([leaf(), leaf()]);
            case 1:
              return core.PSub(leaf(), leaf());
            case 2:
              return core.PMul(
                  coef: BigInt.from(rng.below(5)) - BigInt.two, term: leaf());
            default:
              return leaf();
          }
        }

        final n = 1 + rng.below(3);
        for (var i = 0; i < n; i++) {
          final l = term(), r = term();
          switch (rng.below(6)) {
            case 0:
            case 1:
              asserts.add(core.PEq(v(names[rng.below(3)]), r));
            case 2:
              asserts.add(core.PGt(l, r));
            case 3:
              asserts.add(core.PLe(l, r));
            case 4:
              asserts.add(core.PNEq(l, r));
            default:
              asserts.add(core.PLt(l, r));
          }
        }
        bool holds3(List<BigInt> v) =>
            asserts.every((a) => eval3(a, v) == true);
        var truth = false;
        for (var x = -6; x <= 6 && !truth; x++) {
          for (var y = -6; y <= 6 && !truth; y++) {
            for (var z = -6; z <= 6 && !truth; z++) {
              if (holds3([BigInt.from(x), BigInt.from(y), BigInt.from(z)])) {
                truth = true;
              }
            }
          }
        }
        final e = Engine();
        for (final n in names) {
          e.declareVar(n, const core.SortInt());
        }
        for (final a in asserts) {
          e.assertPred(a);
        }
        final r = e.checkSat();
        if (r is Sat) {
          BigInt g(String n) => r.value.get(n)!.asInt()!;
          expect(holds3([g('x'), g('y'), g('z')]), isTrue,
              reason: 'seed $seed round $round: bad model $asserts');
          sat += 1;
        } else if (r is Unsat) {
          expect(truth, isFalse,
              reason: 'seed $seed round $round: false UNSAT $asserts');
          unsat += 1;
        } else if (r is Unknown) {
          // Allowed.
        }
      }
    }
    expect(sat > 1000 && unsat > 500, isTrue, reason: 'sat=$sat unsat=$unsat');
  }, timeout: const Timeout(Duration(minutes: 30)));
}
