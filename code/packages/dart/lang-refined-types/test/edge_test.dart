/// Edge cases the reference suite does not pin: full Kind
/// coverage, VarId/CmpOp corners, Predicate equality and ordering,
/// smart-constructor shapes, merge/canonicalise corners, lowering
/// shapes, and exact display strings.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart';
import 'package:test/test.dart';

BigInt _i(int n) => BigInt.from(n);

Range _r(int? lo, int? hi, bool incl) => Range(
    lo: lo == null ? null : _i(lo),
    hi: hi == null ? null : _i(hi),
    inclusiveHi: incl);

void main() {
  group('kind corners', () {
    test('type hint aliases', () {
      expect(Kind.fromTypeHint('null'), equals(const KindNil()));
      expect(Kind.fromTypeHint('void'), equals(const KindNil()));
      expect(Kind.fromTypeHint('string'), equals(const KindStr()));
      // Canonical hints win back the short spellings.
      expect(Kind.fromTypeHint('null').asTypeHint(), equals('nil'));
      expect(Kind.fromTypeHint('string').asTypeHint(), equals('str'));
    });

    test('integer bounds for every bounded kind', () {
      expect(const KindI16().integerBounds(), equals((_i(-32768), _i(32767))));
      expect(const KindI32().integerBounds(),
          equals((_i(-2147483648), _i(2147483647))));
      expect(const KindU16().integerBounds(), equals((_i(0), _i(65535))));
      expect(const KindU32().integerBounds(), equals((_i(0), _i(4294967295))));
      // Everything else is unbounded-or-not-integer.
      for (final k in [
        const KindInt(),
        const KindF32(),
        const KindFloat(),
        const KindBool(),
        const KindNil(),
        const KindStr(),
        const KindAny(),
        const KindClassId('C'),
      ]) {
        expect(k.integerBounds(), isNull, reason: '$k');
      }
    });

    test('solver support for every kind', () {
      for (final k in [
        const KindInt(),
        const KindI8(),
        const KindI16(),
        const KindI32(),
        const KindU8(),
        const KindU16(),
        const KindU32(),
        const KindU64(),
        const KindBool(),
      ]) {
        expect(k.isSolverSupported(), isTrue, reason: '$k');
      }
      for (final k in [
        const KindF32(),
        const KindFloat(),
        const KindNil(),
        const KindStr(),
        const KindAny(),
        const KindClassId('C'),
      ]) {
        expect(k.isSolverSupported(), isFalse, reason: '$k');
      }
    });

    test('is integer for every kind', () {
      for (final k in [
        const KindInt(),
        const KindI8(),
        const KindI16(),
        const KindI32(),
        const KindU8(),
        const KindU16(),
        const KindU32(),
        const KindU64(),
      ]) {
        expect(k.isInteger(), isTrue, reason: '$k');
      }
      for (final k in [
        const KindF32(),
        const KindFloat(),
        const KindBool(),
        const KindNil(),
        const KindStr(),
        const KindAny(),
        const KindClassId('C'),
      ]) {
        expect(k.isInteger(), isFalse, reason: '$k');
      }
    });

    test('every kind compares and hashes', () {
      const kinds = [
        KindInt(),
        KindI8(),
        KindI16(),
        KindI32(),
        KindU8(),
        KindU16(),
        KindU32(),
        KindU64(),
        KindF32(),
        KindFloat(),
        KindBool(),
        KindNil(),
        KindStr(),
        KindAny(),
        KindClassId('C'),
      ];
      for (var i = 0; i < kinds.length; i++) {
        for (var j = 0; j < kinds.length; j++) {
          expect(kinds[i] == kinds[j], equals(i == j), reason: '$i vs $j');
        }
        expect(kinds[i].hashCode, equals(kinds[i].hashCode));
      }
      // Hash-distinctness is not required, but siblings differ here.
      expect(kinds.map((k) => k.hashCode).toSet().length, equals(kinds.length));
    });

    test('class ids compare by name', () {
      expect(const KindClassId('A'), equals(const KindClassId('A')));
      expect(const KindClassId('A'), isNot(equals(const KindClassId('B'))));
      expect(const KindClassId('A').hashCode,
          equals(const KindClassId('A').hashCode));
      expect(const KindInt(), isNot(equals(const KindBool())));
    });

    test('display for every kind', () {
      const pairs = [
        (KindI8(), 'i8'),
        (KindI16(), 'i16'),
        (KindI32(), 'i32'),
        (KindU8(), 'u8'),
        (KindU16(), 'u16'),
        (KindU32(), 'u32'),
        (KindU64(), 'u64'),
        (KindF32(), 'f32'),
        (KindFloat(), 'f64'),
        (KindNil(), 'nil'),
        (KindStr(), 'str'),
        (KindAny(), 'any'),
      ];
      for (final (k, s) in pairs) {
        expect(k.toString(), equals(s));
      }
    });
  });

  group('var id and cmp op corners', () {
    test('var ids compare and hash', () {
      expect(const VarId('a'), equals(const VarId('a')));
      expect(const VarId('a'), isNot(equals(const VarId('b'))));
      expect(const VarId('a').hashCode, equals('a'.hashCode));
      expect(const VarId('a').compareTo(const VarId('b')), lessThan(0));
      expect(const VarId('b').compareTo(const VarId('a')), greaterThan(0));
      expect(const VarId('a').compareTo(const VarId('a')), equals(0));
    });

    test('cmp op displays', () {
      expect(CmpOp.Le.toString(), equals('≤'));
      expect(CmpOp.Gt.toString(), equals('>'));
      // Declaration order is the derived order.
      expect(CmpOp.Lt.index < CmpOp.Le.index, isTrue);
      expect(CmpOp.Le.index < CmpOp.Eq.index, isTrue);
      expect(CmpOp.Eq.index < CmpOp.Ge.index, isTrue);
      expect(CmpOp.Ge.index < CmpOp.Gt.index, isTrue);
    });
  });

  group('predicate equality and ordering', () {
    test('variants compare structurally', () {
      expect(_r(0, 10, true), equals(_r(0, 10, true)));
      expect(_r(0, 10, true), isNot(equals(_r(0, 10, false))));
      expect(_r(0, 10, true), isNot(equals(_r(0, 11, true))));
      expect(_r(0, 10, true), isNot(equals(_r(null, 10, true))));
      expect(Membership(values: [_i(1)]), equals(Membership(values: [_i(1)])));
      expect(Membership(values: [_i(1)]),
          isNot(equals(Membership(values: [_i(1), _i(2)]))));
      expect(And([_r(0, 1, true)]), equals(And([_r(0, 1, true)])));
      expect(And([_r(0, 1, true)]), isNot(equals(Or([_r(0, 1, true)]))));
      expect(Not(_r(0, 1, true)), equals(Not(_r(0, 1, true))));
      expect(
          LinearCmp(coefs: [(VarId('x'), _i(2))], op: CmpOp.Lt, rhs: _i(1)),
          equals(LinearCmp(
              coefs: [(VarId('x'), _i(2))], op: CmpOp.Lt, rhs: _i(1))));
      expect(
          LinearCmp(coefs: [(VarId('x'), _i(2))], op: CmpOp.Lt, rhs: _i(1)),
          isNot(equals(LinearCmp(
              coefs: [(VarId('x'), _i(2))], op: CmpOp.Le, rhs: _i(1)))));
      expect(const Opaque(display: 'a'), equals(const Opaque(display: 'a')));
      expect(const Opaque(display: 'a'),
          isNot(equals(const Opaque(display: 'b'))));
    });

    test('hash is canonical order independent', () {
      final p = _r(0, 10, true);
      final q = Membership(values: [_i(5)]);
      expect(And([p, q]).hashCode, equals(And([q, p]).hashCode));
      expect(Or([p, q]).hashCode, equals(Or([q, p]).hashCode));
      expect(p.hashCode, equals(_r(0, 10, true).hashCode));
    });

    test('not hashes its discriminant (no collision with inner)', () {
      // Regression pin: the reference hashes the discriminant for
      // every variant including Not.
      final inner = Membership(values: [_i(1)]);
      expect(Not(inner).hashCode, isNot(equals(inner.hashCode)));
      expect(
        Not(inner).hashCode,
        equals(Not(Membership(values: [_i(1)])).hashCode),
      );
    });

    test('compare orders variants by tag', () {
      final ordered = [
        _r(0, 1, true),
        Membership(values: [_i(1)]),
        And([_r(0, 1, true)]),
        Or([_r(0, 1, true)]),
        Not(_r(0, 1, true)),
        LinearCmp(coefs: [], op: CmpOp.Eq, rhs: _i(0)),
        const Opaque(display: 'x'),
      ];
      for (var i = 0; i < ordered.length; i++) {
        for (var j = 0; j < ordered.length; j++) {
          expect(ordered[i].compareTo(ordered[j]), equals(i.compareTo(j)),
              reason: '$i vs $j');
        }
      }
    });

    test('compare orders fields within variants', () {
      // Range: lo, then hi, then inclusivity.
      expect(_r(0, 9, true).compareTo(_r(1, 9, true)), lessThan(0));
      expect(_r(0, 9, true).compareTo(_r(0, 10, true)), lessThan(0));
      expect(_r(0, 10, false).compareTo(_r(0, 10, true)), lessThan(0));
      expect(_r(null, 9, true).compareTo(_r(0, 9, true)), lessThan(0));
      expect(_r(0, 10, true).compareTo(_r(0, 10, true)), equals(0));
      // Membership: values lexicographically.
      expect(Membership(values: [_i(1)]).compareTo(Membership(values: [_i(2)])),
          lessThan(0));
      expect(
          Membership(values: [_i(1)])
              .compareTo(Membership(values: [_i(1), _i(2)])),
          lessThan(0));
      // And/Or: parts lexicographically.
      expect(
          And([_r(0, 1, true)]).compareTo(And([_r(0, 2, true)])), lessThan(0));
      expect(
          Or([_r(0, 1, true), _r(9, 9, true)]).compareTo(Or([_r(0, 1, true)])),
          greaterThan(0));
      // Not: inner.
      expect(Not(_r(0, 1, true)).compareTo(Not(_r(0, 2, true))), lessThan(0));
      // LinearCmp: coefs, then op, then rhs.
      LinearCmp lc(List<(VarId, BigInt)> c, CmpOp op, int r) =>
          LinearCmp(coefs: c, op: op, rhs: _i(r));
      expect(
          lc([(VarId('a'), _i(1))], CmpOp.Eq, 0)
              .compareTo(lc([(VarId('b'), _i(1))], CmpOp.Eq, 0)),
          lessThan(0));
      expect(
          lc([(VarId('a'), _i(1))], CmpOp.Eq, 0)
              .compareTo(lc([(VarId('a'), _i(2))], CmpOp.Eq, 0)),
          lessThan(0));
      expect(lc([], CmpOp.Lt, 0).compareTo(lc([], CmpOp.Gt, 0)), lessThan(0));
      expect(lc([], CmpOp.Eq, 0).compareTo(lc([], CmpOp.Eq, 1)), lessThan(0));
      // Opaque: display.
      expect(const Opaque(display: 'a').compareTo(const Opaque(display: 'b')),
          lessThan(0));
    });
  });

  group('smart constructor shapes', () {
    test('and keeps non-and structure', () {
      final o = Or([_r(0, 1, true), _r(2, 3, true)]);
      // Or is not flattened into And.
      expect(Predicate.and([o]), equals(o));
      // Tautology + tautology collapses to one tautology.
      expect(
          Predicate.and([
            Range(lo: null, hi: null, inclusiveHi: false),
            Range(lo: null, hi: null, inclusiveHi: true),
          ]),
          equals(Range(lo: null, hi: null, inclusiveHi: true)));
    });

    test('or keeps non-or structure', () {
      final a = And([_r(0, 1, true), _r(2, 3, true)]);
      expect(Predicate.or([a]), equals(a));
      // Empty memberships are dropped, leaving the rest.
      expect(
          Predicate.or([
            Membership(values: []),
            Membership(values: [_i(1)])
          ]),
          equals(Membership(values: [_i(1)])));
    });

    test('not wraps once', () {
      final p = _r(0, 1, true);
      final n = Predicate.not(p);
      expect(n, equals(Not(p)));
      expect(n, isA<Not>());
    });
  });

  group('simplify and merge corners', () {
    test('simplify flattens and merges nested', () {
      final p = And([
        And([
          _r(0, 100, true),
          _r(50, 200, true),
        ]),
      ]);
      expect(p.simplify(), equals(_r(50, 100, true)));
    });

    test('simplify merges exclusivity tightly', () {
      // [0,10] ∧ [0,10) → [0,10).
      final p = And([_r(0, 10, true), _r(0, 10, false)]);
      expect(p.simplify(), equals(_r(0, 10, false)));
      // Order independent.
      final q = And([_r(0, 10, false), _r(0, 10, true)]);
      expect(q.simplify(), equals(_r(0, 10, false)));
    });

    test('simplify merges half bounded ranges', () {
      final p = And([_r(0, null, true), _r(null, 100, true)]);
      expect(p.simplify(), equals(_r(0, 100, true)));
    });

    test('simplify keeps mixed conjunctions', () {
      final p = And([
        _r(0, 10, true),
        Membership(values: [_i(5)])
      ]);
      final s = p.simplify();
      expect(s, isA<And>());
      expect((s as And).parts.length, equals(2));
    });

    test('simplify distributes over or and not', () {
      final p = Or([_r(0, 1, true), _r(0, 1, true), _r(2, 3, true)]);
      final s = p.simplify();
      expect(s, isA<Or>());
      expect((s as Or).parts.length, equals(2));
      expect(Not(Not(_r(0, 1, true))).simplify(), equals(_r(0, 1, true)));
      // Leaves simplify to themselves.
      expect(_r(0, 1, true).simplify(), equals(_r(0, 1, true)));
      expect(const Opaque(display: 'x').simplify(),
          equals(const Opaque(display: 'x')));
    });

    test('empty and simplifies to tautology', () {
      expect(And([]).simplify(),
          equals(Range(lo: null, hi: null, inclusiveHi: true)));
    });
  });

  group('canonicalise corners', () {
    test('canonicalise sorts membership values', () {
      expect(Membership(values: [_i(3), _i(1), _i(3), _i(2)]).canonicalise(),
          equals(Membership(values: [_i(1), _i(2), _i(3)])));
    });

    test('canonicalise eliminates double negation', () {
      expect(Not(Not(_r(0, 1, true))).canonicalise(), equals(_r(0, 1, true)));
    });

    test('canonicalise leaves scalars alone', () {
      expect(_r(0, 1, true).canonicalise(), equals(_r(0, 1, true)));
      expect(const Opaque(display: 'x').canonicalise(),
          equals(const Opaque(display: 'x')));
      final l =
          LinearCmp(coefs: [(VarId('x'), _i(1))], op: CmpOp.Eq, rhs: _i(0));
      expect(l.canonicalise(), equals(l));
    });
  });

  group('lowering shapes', () {
    test('one sided ranges lower to single comparisons', () {
      final ge = _r(5, null, true).toConstraintPredicate('x')!;
      expect(ge, isA<core.PGe>());
      final le = _r(null, 5, true).toConstraintPredicate('x')!;
      expect(le, isA<core.PLe>());
      final lt = _r(null, 5, false).toConstraintPredicate('x')!;
      expect(lt, isA<core.PLt>());
    });

    test('empty membership lowers to false', () {
      expect(Membership(values: []).toConstraintPredicate('x'),
          equals(const core.PBool(false)));
    });

    test('opaque poisons and or not', () {
      const o = Opaque(display: 'x');
      expect(And([_r(0, 1, true), o]).toConstraintPredicate('x'), isNull);
      expect(Or([o]).toConstraintPredicate('x'), isNull);
      expect(Not(o).toConstraintPredicate('x'), isNull);
      // But clean trees lower fully.
      expect(And([_r(0, 1, true)]).toConstraintPredicate('x'), isNotNull);
    });

    test('linear cmp shapes', () {
      // coef 1 stays a bare variable.
      final bare =
          LinearCmp(coefs: [(VarId('x'), _i(1))], op: CmpOp.Ge, rhs: _i(0));
      final lowered = bare.toConstraintPredicate('target')!;
      expect(lowered, isA<core.PGe>());
      expect((lowered as core.PGe).a, equals(core.PVar('x')));
      // Empty coefs lower to an empty sum.
      final empty = LinearCmp(coefs: [], op: CmpOp.Eq, rhs: _i(0));
      final loweredEmpty = empty.toConstraintPredicate('target')!;
      expect(loweredEmpty, isA<core.PEq>());
      expect((loweredEmpty as core.PEq).a, equals(core.PAdd([])));
      // Every op lowers to its counterpart.
      const ops = {
        CmpOp.Lt: core.PLt,
        CmpOp.Le: core.PLe,
        CmpOp.Eq: core.PEq,
        CmpOp.Ge: core.PGe,
        CmpOp.Gt: core.PGt,
      };
      for (final entry in ops.entries) {
        final p =
            LinearCmp(coefs: [(VarId('x'), _i(1))], op: entry.key, rhs: _i(0));
        expect(p.toConstraintPredicate('t'), isA<core.Predicate>());
        expect(p.toConstraintPredicate('t').runtimeType, equals(entry.value));
      }
    });
  });

  group('exact display strings', () {
    test('displays pin every shape', () {
      expect(Or([_r(0, 1, true), _r(2, 3, true)]).toString(),
          equals('(x ∈ [0, 1] ∨ x ∈ [2, 3])'));
      expect(
          LinearCmp(
            coefs: [
              (VarId('i'), _i(1)),
              (VarId('j'), _i(2)),
            ],
            op: CmpOp.Lt,
            rhs: _i(10),
          ).toString(),
          equals('i + 2·j < 10'));
      expect(const Opaque(display: 'user_pred').toString(),
          equals('<opaque: user_pred>'));
      expect(_r(0, null, true).toString(), equals('x ∈ [0, +∞)'));
      expect(_r(null, 10, true).toString(), equals('x ∈ (−∞, 10]'));
      expect(_r(null, 10, false).toString(), equals('x ∈ (−∞, 10)'));
      expect(Membership(values: []).toString(), equals('x ∈ {}'));
      expect(Not(_r(0, 10, true)).toString(), equals('¬(x ∈ [0, 10])'));
      expect(And([_r(0, 1, true), _r(2, 3, true)]).toString(),
          equals('(x ∈ [0, 1] ∧ x ∈ [2, 3])'));
    });
  });

  group('refined type corners', () {
    test('display str direct', () {
      expect(
          RefinedType.unrefined(const KindInt()).displayStr(), equals('i64'));
      expect(RefinedType.refined(const KindBool(), _r(0, 1, true)).displayStr(),
          equals('bool where x ∈ [0, 1]'));
    });

    test('equality and hash', () {
      final a = RefinedType.refined(const KindInt(), _r(0, 1, true));
      final b = RefinedType.refined(const KindInt(), _r(0, 1, true));
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a,
          isNot(equals(RefinedType.refined(const KindBool(), _r(0, 1, true)))));
      expect(a,
          isNot(equals(RefinedType.refined(const KindInt(), _r(0, 2, true)))));
      expect(a, isNot(equals(RefinedType.unrefined(const KindInt()))));
    });
  });
}
