/// Property tests for the logic-core lane over the in-lane `pbt`
/// package: unification laws, substitution purity, and the exact-display
/// superset property. Fixed seeds, so each property reproduces exactly.
library;

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:coding_adventures_logic_core/logic_core.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<int> smallInt(int lo, int hi) =>
    Gen.integer(BigInt.from(lo), BigInt.from(hi)).map((i) => i.toInt());

/// Small ground terms (atoms, ints, shallow compounds) for unification laws.
/// Branches lazily at sample time so construction never recurses.
Gen<Term> groundTerm(int depth) => Gen((rng) {
      const atoms = ['a', 'b', 'foo', 'bar', '[]'];
      final pick = rng.bounded(depth <= 0 ? 2 : 3);
      if (pick == 0) return atom(atoms[rng.bounded(atoms.length)]);
      if (pick == 1) {
        return intTerm(Gen.integer(BigInt.from(-100), BigInt.from(100))
            .sample(rng)
            .toInt());
      }
      const functors = ['f', 'g', 'p'];
      return compound(functors[rng.bounded(3)], [
        groundTerm(depth - 1).sample(rng),
        groundTerm(depth - 1).sample(rng),
      ]);
    });

/// Terms that may contain variables (fresh ids each sample).
Gen<Term> openTerm(int depth) => Gen((rng) {
      final pick = rng.bounded(depth <= 0 ? 2 : 3);
      if (pick == 0) return groundTerm(0).sample(rng);
      if (pick == 1) {
        return VarTerm(LogicVar.fresh('V${rng.bounded(4)}'));
      }
      const functors = ['f', 'p'];
      return compound(functors[rng.bounded(2)], [
        openTerm(depth - 1).sample(rng),
        openTerm(depth - 1).sample(rng),
      ]);
    });

Gen<String> hostileText() {
  const pieces = [
    'a',
    'Z',
    '0',
    '9',
    ' ',
    '"',
    '\\',
    '\n',
    '\t',
    '(',
    ')',
    ',',
    '.',
    '_',
    'é',
    '中',
  ];
  return Gen.list(0, 12, smallInt(0, pieces.length - 1))
      .map((idx) => idx.map((i) => pieces[i]).join());
}

void main() {
  group('properties', () {
    test('unify is reflexive on ground terms', () {
      check(
        'unify-reflexive',
        checkProperty<Term>(
          BigInt.from(201),
          PbtOptions(numTests: 300, seed: BigInt.from(201)),
          (rng) => groundTerm(3).sample(rng),
          (t) => unify(t, t, Substitution.empty()) != null,
        ),
      );
    });

    test('unify success is symmetric', () {
      check(
        'unify-symmetric',
        checkProperty<(Term, Term)>(
          BigInt.from(202),
          PbtOptions(numTests: 300, seed: BigInt.from(202)),
          (rng) => Gen.tuple2(openTerm(2), openTerm(2)).sample(rng),
          (ab) {
            final fwd = unify(ab.$1, ab.$2, Substitution.empty());
            final bwd = unify(ab.$2, ab.$1, Substitution.empty());
            return (fwd == null) == (bwd == null);
          },
        ),
      );
    });

    test('unified pairs walk equal at every depth', () {
      check(
        'unify-walk-equal',
        checkProperty<(Term, Term)>(
          BigInt.from(203),
          PbtOptions(numTests: 300, seed: BigInt.from(203)),
          (rng) => Gen.tuple2(openTerm(2), openTerm(2)).sample(rng),
          (ab) {
            final s = unify(ab.$1, ab.$2, Substitution.empty());
            if (s == null) return true;
            // `walk` itself is shallow (by design, like the reference), so
            // compare recursively: the true unification invariant.
            bool deepEqual(Term a, Term b) {
              final x = s.walk(a);
              final y = s.walk(b);
              if (x is CompoundTerm && y is CompoundTerm) {
                if (x.functor != y.functor || x.args.length != y.args.length) {
                  return false;
                }
                for (var i = 0; i < x.args.length; i++) {
                  if (!deepEqual(x.args[i], y.args[i])) return false;
                }
                return true;
              }
              return x == y;
            }

            return deepEqual(ab.$1, ab.$2);
          },
        ),
      );
    });

    test('walk is idempotent', () {
      check(
        'walk-idempotent',
        checkProperty<(Term, Term)>(
          BigInt.from(204),
          PbtOptions(numTests: 300, seed: BigInt.from(204)),
          (rng) => Gen.tuple2(openTerm(2), openTerm(2)).sample(rng),
          (ab) {
            final s = unify(ab.$1, ab.$2, Substitution.empty()) ??
                Substitution.empty();
            return s.walk(s.walk(ab.$1)) == s.walk(ab.$1) &&
                s.walk(s.walk(ab.$2)) == s.walk(ab.$2);
          },
        ),
      );
    });

    test('extend never mutates', () {
      check(
        'extend-pure',
        checkProperty<(Term, Term)>(
          BigInt.from(205),
          PbtOptions(numTests: 300, seed: BigInt.from(205)),
          (rng) => Gen.tuple2(openTerm(2), openTerm(2)).sample(rng),
          (ab) {
            final before = Substitution.empty();
            final v = LogicVar.fresh('W');
            final after = before.extend(v.id, ab.$1);
            return before.isEmpty &&
                before.length == 0 &&
                after.length == 1 &&
                after.walkVar(v) == ab.$1;
          },
        ),
      );
    });

    test('numbers never cross variants', () {
      check(
        'number-variant-distinct',
        checkProperty<BigInt>(
          BigInt.from(206),
          PbtOptions(numTests: 200, seed: BigInt.from(206)),
          (rng) =>
              Gen.integer(BigInt.from(-1000), BigInt.from(1000)).sample(rng),
          (i) {
            final n = i.toInt();
            final d = n.toDouble();
            final empty = Substitution.empty();
            return unify(intTerm(n), float(d), empty) == null &&
                unify(intTerm(n), exact(BigDecimal.parse('$n.0')), empty) ==
                    null &&
                unify(float(d), exact(BigDecimal.parse('$n.0')), empty) == null;
          },
        ),
      );
    });

    test('exact display matches float display within f64 budget', () {
      check(
        'exact-superset',
        checkProperty<(BigInt, int)>(
          BigInt.from(207),
          PbtOptions(numTests: 300, seed: BigInt.from(207)),
          (rng) => Gen.tuple2(
            Gen.integer(BigInt.from(-99999999999999999),
                BigInt.from(99999999999999999)),
            smallInt(0, 6),
          ).sample(rng),
          (ms) {
            final dec =
                BigDecimal.fromParts(BigInteger.fromBigInt(ms.$1), ms.$2);
            if (dec.significantDigits() > 17) return true;
            return exact(dec).toString() == float(dec.toDouble()).toString();
          },
        ),
      );
    });

    test('display is deterministic', () {
      check(
        'display-deterministic',
        checkProperty<(Term, String)>(
          BigInt.from(208),
          PbtOptions(numTests: 300, seed: BigInt.from(208)),
          (rng) => Gen.tuple2(openTerm(2), hostileText()).sample(rng),
          (ts) {
            final withStr = compound('p', [ts.$1, string(ts.$2)]);
            return withStr.toString() == withStr.toString() &&
                ts.$1.toString() == ts.$1.toString();
          },
        ),
      );
    });
  });
}
