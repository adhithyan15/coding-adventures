/// Property tests for `coding_adventures_lang_refined_types`,
/// using the in-lane `pbt` package: simplification and
/// canonicalisation laws, lowering totality, smart-constructor
/// identities, and hash/order consistency — all with fixed seeds.
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<BigInt> _smallInt() => Gen.integer(BigInt.from(-20), BigInt.from(20));

Gen<String> _varName() =>
    Gen.list(1, 3, Gen.integer(BigInt.from(97), BigInt.from(99)))
        .map((cs) => cs.map((c) => String.fromCharCode(c.toInt())).join());

Gen<String> _display() =>
    Gen.list(0, 6, Gen.integer(BigInt.from(97), BigInt.from(100)))
        .map((cs) => cs.map((c) => String.fromCharCode(c.toInt())).join());

Gen<CmpOp> _cmpOp() => Gen.integer(BigInt.zero, BigInt.from(4))
    .map((i) => CmpOp.values[i.toInt()]);

Gen<BigInt?> _optInt() =>
    Gen.tuple2(Gen.boolean(), _smallInt()).map((t) => t.$1 ? null : t.$2);

Gen<Predicate> _pred(int depth) {
  Gen<Predicate> atom() => Gen.oneOf([
        Gen.tuple3(_optInt(), _optInt(), Gen.boolean())
            .map((t) => Range(lo: t.$1, hi: t.$2, inclusiveHi: t.$3)),
        Gen.list(0, 3, _smallInt()).map((vs) => Membership(values: vs)),
        _display().map((d) => Opaque(display: d)),
      ]);
  if (depth <= 0) {
    return atom();
  }
  final sub = _pred(depth - 1);
  return Gen.oneOf([
    atom(),
    Gen.list(0, 3, sub).map(And.new),
    Gen.list(0, 3, sub).map(Or.new),
    sub.map(Not.new),
    Gen.tuple2(Gen.list(0, 3, Gen.tuple2(_varName(), _smallInt())),
            Gen.tuple2(_cmpOp(), _smallInt()))
        .map((t) => LinearCmp(
            coefs: [for (final c in t.$1) (VarId(c.$1), c.$2)],
            op: t.$2.$1,
            rhs: t.$2.$2)),
  ]);
}

/// Whether [p] contains an [Opaque] node anywhere.
bool _containsOpaque(Predicate p) {
  if (p is Opaque) {
    return true;
  } else if (p is And) {
    return p.parts.any(_containsOpaque);
  } else if (p is Or) {
    return p.parts.any(_containsOpaque);
  } else if (p is Not) {
    return _containsOpaque(p.inner);
  }
  return false;
}

void main() {
  group('properties', () {
    test('simplify reaches a fixed point after two passes', () {
      // NOTE: simplify is *not* idempotent — flattening after dedup
      // can surface new duplicates (reference-faithful; the
      // differential verifies both sides agree, including on the
      // second application). It is stable from the second pass on.
      final gen = _pred(3);
      _check(
        'simplify fixed point',
        checkProperty<Predicate>(
          BigInt.from(3301),
          PbtOptions(numTests: 300, seed: BigInt.from(3301)),
          (rng) => gen.sample(rng),
          (p) {
            final twice = p.simplify().simplify();
            return twice.simplify() == twice;
          },
        ),
      );
    });

    test('canonicalise is order free and doubly stable', () {
      // Same flatten-after-sort quirk as simplify: order freedom
      // and hash stability hold, but the fixed point needs two
      // passes (reference-faithful; differential-verified).
      final gen = Gen.tuple2(_pred(2), _pred(2));
      _check(
        'canonicalise laws',
        checkProperty<(Predicate, Predicate)>(
          BigInt.from(3302),
          PbtOptions(numTests: 300, seed: BigInt.from(3302)),
          (rng) => gen.sample(rng),
          (t) {
            final (a, b) = t;
            final ab = And([a, b]).canonicalise();
            final ba = And([b, a]).canonicalise();
            final twice = ab.canonicalise();
            return ab == ba &&
                twice.canonicalise() == twice &&
                And([a, b]).hashCode == And([b, a]).hashCode;
          },
        ),
      );
    });

    test('lowering is total iff opaque free', () {
      final gen = _pred(3);
      _check(
        'lowering totality',
        checkProperty<Predicate>(
          BigInt.from(3303),
          PbtOptions(numTests: 300, seed: BigInt.from(3303)),
          (rng) => gen.sample(rng),
          (p) => (p.toConstraintPredicate('x') == null) == _containsOpaque(p),
        ),
      );
    });

    test('smart constructor identities', () {
      // The single-element identities hold except where the smart
      // constructors deliberately reshape: And inputs are flattened,
      // tautologies dropped (and), empty memberships dropped (or),
      // and double negations unwrapped twice (not). Each exception
      // is reference behavior, verified per-instance by the
      // differential's and1/or1/not2 verdicts.
      final gen = _pred(2);
      _check(
        'smart identities',
        checkProperty<Predicate>(
          BigInt.from(3304),
          PbtOptions(numTests: 200, seed: BigInt.from(3304)),
          (rng) => gen.sample(rng),
          (p) {
            final andOk = p is And ||
                (p is Range && p.lo == null && p.hi == null) ||
                Predicate.and([p]) == p;
            final orOk = p is Or ||
                (p is Membership && p.values.isEmpty) ||
                Predicate.or([p]) == p;
            final notOk = (p is Not && p.inner is Not) ||
                Predicate.not(Predicate.not(p)) == p;
            return andOk && orOk && notOk;
          },
        ),
      );
    });

    test('compare is antisymmetric and exact', () {
      final gen = Gen.tuple2(_pred(2), _pred(2));
      _check(
        'compare laws',
        checkProperty<(Predicate, Predicate)>(
          BigInt.from(3305),
          PbtOptions(numTests: 300, seed: BigInt.from(3305)),
          (rng) => gen.sample(rng),
          (t) {
            final (a, b) = t;
            final ab = a.compareTo(b);
            final ba = b.compareTo(a);
            return ab.sign == -ba.sign && ((ab == 0) == (a == b));
          },
        ),
      );
    });
  });
}
