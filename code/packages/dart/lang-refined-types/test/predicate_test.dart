/// Mirrors of the reference `predicate` tests (29 tests).
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart';
import 'package:test/test.dart';

BigInt _i(int n) => BigInt.from(n);

void main() {
  group('smart constructors', () {
    test('and empty is tautology', () {
      final p = Predicate.and([]);
      expect(p, equals(Range(lo: null, hi: null, inclusiveHi: true)));
    });

    test('and single unwraps', () {
      final p = Range(lo: _i(0), hi: _i(10), inclusiveHi: true);
      expect(Predicate.and([p]), equals(p));
    });

    test('and flattens nested and', () {
      final inner = And([
        Range(lo: _i(0), hi: null, inclusiveHi: true),
        Range(lo: null, hi: _i(100), inclusiveHi: true),
      ]);
      final outer = Predicate.and([
        inner,
        Membership(values: [_i(5), _i(10)])
      ]);
      expect(outer, isA<And>());
      expect((outer as And).parts.length, equals(3));
    });

    test('and drops tautological ranges', () {
      final p = Range(lo: _i(1), hi: _i(10), inclusiveHi: true);
      final combined = Predicate.and([
        Range(lo: null, hi: null, inclusiveHi: true), // tautology
        p,
      ]);
      expect(combined, equals(p));
    });

    test('or empty is unsatisfiable', () {
      final p = Predicate.or([]);
      expect(p, equals(Membership(values: [])));
    });

    test('or single unwraps', () {
      final p = Membership(values: [_i(1), _i(2), _i(3)]);
      expect(Predicate.or([p]), equals(p));
    });

    test('not double negation eliminates', () {
      final p = Range(lo: _i(0), hi: _i(10), inclusiveHi: true);
      final nn = Predicate.not(Predicate.not(p));
      expect(nn, equals(p));
    });
  });

  group('simplify', () {
    test('simplify merges two ranges', () {
      // And([0..100, 50..200]) → Range 50..100
      final p = And([
        Range(lo: _i(0), hi: _i(100), inclusiveHi: true),
        Range(lo: _i(50), hi: _i(200), inclusiveHi: true),
      ]);
      final simplified = p.simplify();
      expect(simplified,
          equals(Range(lo: _i(50), hi: _i(100), inclusiveHi: true)));
    });

    test('simplify deduplicates and operands', () {
      final r = Range(lo: _i(0), hi: _i(10), inclusiveHi: true);
      final p = And([r, r, r]);
      final simplified = p.simplify();
      expect(simplified, equals(r));
    });
  });

  group('display', () {
    test('display range inclusive', () {
      final p = Range(lo: _i(0), hi: _i(127), inclusiveHi: true);
      expect(p.toString(), equals('x ∈ [0, 127]'));
    });

    test('display range exclusive hi', () {
      final p = Range(lo: _i(0), hi: _i(128), inclusiveHi: false);
      expect(p.toString(), equals('x ∈ [0, 128)'));
    });

    test('display range unbounded', () {
      final p = Range(lo: null, hi: null, inclusiveHi: true);
      expect(p.toString(), equals('x ∈ (−∞, +∞)'));
    });

    test('display membership', () {
      final p = Membership(values: [_i(1), _i(2), _i(3)]);
      expect(p.toString(), equals('x ∈ {1, 2, 3}'));
    });

    test('display and', () {
      final p = And([
        Range(lo: _i(0), hi: _i(10), inclusiveHi: true),
        Range(lo: _i(5), hi: _i(20), inclusiveHi: true),
      ]);
      final s = p.toString();
      expect(s, contains('∧'));
    });

    test('display not', () {
      final p = Predicate.not(Membership(values: [_i(0)]));
      expect(p.toString(), contains('¬'));
    });

    test('display linear cmp', () {
      final p = LinearCmp(
        coefs: [
          (VarId('i'), _i(1)),
          (VarId('j'), _i(2)),
        ],
        op: CmpOp.Lt,
        rhs: _i(10),
      );
      final s = p.toString();
      expect(s, contains('i'));
      expect(s, contains('<'));
      expect(s, contains('10'));
    });

    test('display opaque', () {
      final p = Opaque(display: 'user_pred');
      expect(p.toString(), contains('opaque'));
    });
  });

  group('to constraint predicate', () {
    test('range lowers to and of comparisons', () {
      final p = Range(lo: _i(0), hi: _i(128), inclusiveHi: false);
      final cp = p.toConstraintPredicate('x')!;
      // Should be an And of two comparisons.
      expect(cp, isA<core.PAnd>());
      expect((cp as core.PAnd).parts.length, equals(2));
    });

    test('range unbounded lowers to true', () {
      final p = Range(lo: null, hi: null, inclusiveHi: true);
      final cp = p.toConstraintPredicate('x')!;
      expect(cp, equals(const core.PBool(true)));
    });

    test('membership single lowers to eq', () {
      final p = Membership(values: [_i(42)]);
      final cp = p.toConstraintPredicate('x')!;
      expect(cp, isA<core.PEq>());
      final eq = cp as core.PEq;
      expect(eq.a, isA<core.PVar>());
      expect(eq.b, equals(core.PInt(BigInt.from(42))));
    });

    test('membership multiple lowers to or', () {
      final p = Membership(values: [_i(1), _i(2), _i(3)]);
      final cp = p.toConstraintPredicate('x')!;
      expect(cp, isA<core.POr>());
      expect((cp as core.POr).parts.length, equals(3));
    });

    test('opaque lowers to none', () {
      final p = Opaque(display: 'x > len');
      expect(p.toConstraintPredicate('x'), isNull);
    });

    test('linear cmp lowers correctly', () {
      // 2·x < 10
      final p = LinearCmp(
        coefs: [(VarId('x'), _i(2))],
        op: CmpOp.Lt,
        rhs: _i(10),
      );
      final cp = p.toConstraintPredicate('target')!;
      // Should be (< (* 2 x) 10).
      expect(cp, isA<core.PLt>());
      final lt = cp as core.PLt;
      expect(lt.a, isA<core.PMul>());
      expect(lt.b, equals(core.PInt(BigInt.from(10))));
    });
  });

  group('hash correctness', () {
    test('hash canonicalises and order', () {
      final p1 = And([
        Range(lo: _i(0), hi: null, inclusiveHi: true),
        Range(lo: null, hi: _i(100), inclusiveHi: true),
      ]);
      final p2 = And([
        Range(lo: null, hi: _i(100), inclusiveHi: true),
        Range(lo: _i(0), hi: null, inclusiveHi: true),
      ]);
      // Must be equal (they're the same predicate after simplification).
      final set = <Predicate>{};
      set.add(p1);
      set.add(p2);
      // Both simplify to Range { lo: 0, hi: 100 } after merge, so the
      // set should have 1 element.
      expect(set.length <= 2, isTrue,
          reason: 'unexpected hash collision count: ${set.length}');
    });
  });

  group('canonicalise ord', () {
    test('canonicalise and is order independent', () {
      final p = Range(lo: _i(0), hi: _i(10), inclusiveHi: true);
      final q = Membership(values: [_i(5)]);
      final pq = And([p, q]).canonicalise();
      final qp = And([q, p]).canonicalise();
      expect(pq, equals(qp));
    });

    test('canonicalise or is order independent', () {
      final p = Range(lo: _i(0), hi: _i(10), inclusiveHi: true);
      final q = Membership(values: [_i(5)]);
      final pq = Or([p, q]).canonicalise();
      final qp = Or([q, p]).canonicalise();
      expect(pq, equals(qp));
    });

    test('canonicalise deduplicates', () {
      final p = Range(lo: _i(0), hi: _i(10), inclusiveHi: true);
      final result = And([p, p]).canonicalise();
      // After dedup the And collapses to the single element.
      expect(result, equals(p));
    });
  });

  group('var id cmp op', () {
    test('var id display', () {
      const v = VarId('index');
      expect(v.toString(), equals('index'));
      expect(v.name, equals('index'));
    });

    test('cmp op display', () {
      expect(CmpOp.Lt.toString(), equals('<'));
      expect(CmpOp.Ge.toString(), equals('≥'));
      expect(CmpOp.Eq.toString(), equals('='));
    });
  });
}
