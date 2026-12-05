/// Coverage-closing extras beyond the reference mirrors: value
/// semantics, display edges, and every unify/occurs arm.
library;

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:coding_adventures_logic_core/logic_core.dart';
import 'package:test/test.dart';

void main() {
  group('numbers', () {
    test('lossy export by variant', () {
      expect(const IntNumber(42).toDoubleLossy(), equals(42.0));
      expect(const FloatNumber(0.5).toDoubleLossy(), equals(0.5));
      expect(ExactNumber(BigDecimal.parse('0.1')).toDoubleLossy(), equals(0.1));
    });

    test('numbers compare and hash by variant', () {
      final nums = <LogicNumber>[
        const IntNumber(1),
        const IntNumber(2),
        const FloatNumber(1.0),
        const FloatNumber(2.0),
        ExactNumber(BigDecimal.parse('1.0')),
        ExactNumber(BigDecimal.parse('2.0')),
      ];
      for (var i = 0; i < nums.length; i++) {
        for (var j = 0; j < nums.length; j++) {
          expect(nums[i] == nums[j], equals(i == j));
        }
      }
      final set = <LogicNumber>{};
      for (final n in nums) {
        set.add(n);
      }
      expect(set.length, equals(6));
      // NaN follows Dart/Rust float equality (never equal, even to itself).
      expect(const FloatNumber(double.nan) == const FloatNumber(double.nan),
          isFalse);
    });
  });

  group('variables', () {
    test('anonymous display and value semantics', () {
      final anon = LogicVar.fresh();
      expect(anon.displayName, isNull);
      expect(anon.toString(), equals('_G${anon.id}'));
      final named = freshVar('X');
      expect(named.toString(), equals('X'));
      expect(named == freshVar('X'), isFalse);
      expect(named == named, isTrue);
      expect(named == 'X', isFalse);
      final set = <LogicVar>{};
      set.add(named);
      set.add(named);
      set.add(anon);
      expect(set.length, equals(2));
    });
  });

  group('terms', () {
    test('terms compare and hash by variant', () {
      final x = freshVar('X');
      final terms = <Term>[
        atom('a'),
        atom('b'),
        intTerm(1),
        float(1.0),
        string('a'),
        VarTerm(x),
        compound('f', [atom('a')]),
        compound('f', [atom('a'), atom('b')]),
        compound('g', [atom('a')]),
        compound('f', [atom('b')]),
      ];
      for (var i = 0; i < terms.length; i++) {
        for (var j = 0; j < terms.length; j++) {
          expect(terms[i] == terms[j], equals(i == j), reason: '$i vs $j');
        }
      }
      expect(atom('a') == 'a', isFalse);
      final set = <Term>{};
      for (final t in terms) {
        set.add(t);
      }
      expect(set.length, equals(terms.length));
    });

    test('display edges', () {
      expect(compound('f', []).toString(), equals('f()'));
      expect(logicList([]).toString(), equals('[]'));
      expect(string('a"b\nc').toString(), equals('"a\\"b\\nc"'));
      expect(VarTerm(freshVar('Q')).toString(), equals('Q'));
    });
  });

  group('unify extras', () {
    test('same variable both sides succeeds', () {
      final x = freshVar('X');
      final s = unify(VarTerm(x), VarTerm(x), Substitution.empty());
      expect(s, equals(Substitution.empty()));
    });

    test('variable on the right binds', () {
      final x = freshVar('X');
      final s = unify(atom('homer'), VarTerm(x), Substitution.empty());
      expect(s, isNotNull);
      expect(s!.walkVar(x), equals(atom('homer')));
    });

    test('equal numbers and strings unify', () {
      expect(unify(intTerm(7), intTerm(7), Substitution.empty()),
          equals(Substitution.empty()));
      expect(unify(float(0.5), float(0.5), Substitution.empty()),
          equals(Substitution.empty()));
      expect(unify(string('s'), string('s'), Substitution.empty()),
          equals(Substitution.empty()));
      expect(
          unify(exact(BigDecimal.parse('1.50')), exact(BigDecimal.parse('1.5')),
              Substitution.empty()),
          equals(Substitution.empty()));
    });

    test('cross-type pairs fail', () {
      final empty = Substitution.empty();
      expect(unify(atom('a'), intTerm(1), empty), isNull);
      expect(unify(intTerm(1), atom('a'), empty), isNull);
      expect(unify(atom('a'), string('a'), empty), isNull);
      expect(unify(intTerm(1), string('1'), empty), isNull);
      expect(unify(atom('a'), compound('a', []), empty), isNull);
      expect(unify(float(1.0), exact(BigDecimal.parse('1.0')), empty), isNull);
    });

    test('late argument failure fails the compound', () {
      final x = freshVar('X');
      final query = compound('father', [VarTerm(x), atom('a')]);
      final fact = compound('father', [atom('b'), atom('c')]);
      expect(unify(query, fact, Substitution.empty()), isNull);
    });

    test('occurs check fires from the right side', () {
      final x = freshVar('X');
      expect(
          unify(compound('f', [VarTerm(x)]), VarTerm(x), Substitution.empty()),
          isNull);
    });

    test('variable unifies with open compound', () {
      // X = f(Y) succeeds (Y is free, so no cycle); covers the
      // occurs-check inequality arm.
      final x = freshVar('X');
      final y = freshVar('Y');
      final s =
          unify(VarTerm(x), compound('f', [VarTerm(y)]), Substitution.empty());
      expect(s, isNotNull);
      expect(s!.walkVar(x), equals(compound('f', [VarTerm(y)])));
    });
  });

  group('substitution extras', () {
    test('substitutions compare and hash by bindings', () {
      final x = freshVar('X');
      final y = freshVar('Y');
      final a = Substitution.empty().extend(x.id, atom('a'));
      final b = Substitution.empty().extend(x.id, atom('a'));
      final c = Substitution.empty().extend(x.id, atom('b'));
      final d =
          Substitution.empty().extend(x.id, atom('a')).extend(y.id, atom('a'));
      expect(a == b, isTrue);
      expect(a == c, isFalse);
      expect(a == d, isFalse);
      expect(a == Substitution.empty(), isFalse);
      expect(a == atom('a'), isFalse);
      expect(a.hashCode, equals(b.hashCode));
      final set = <Substitution>{};
      set.add(a);
      set.add(b);
      set.add(c);
      expect(set.length, equals(2));
      expect(a.toString(), contains(': a')); // 'Substitution({id: a})'
    });

    test('walk of ground terms is identity', () {
      final s = Substitution.empty();
      expect(s.walk(atom('a')), equals(atom('a')));
      expect(s.walk(intTerm(3)), equals(intTerm(3)));
    });
  });
}
