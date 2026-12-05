/// Unit tests for the logic-core lane, mirroring the reference suite
/// test-for-test (18 tests).
library;

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:coding_adventures_logic_core/logic_core.dart';
import 'package:test/test.dart';

NumTerm exact(String s) => NumTerm(ExactNumber(BigDecimal.parse(s)));

void main() {
  group('terms', () {
    test('atom displays as its name', () {
      expect(atom('homer').toString(), equals('homer'));
    });

    test('int and float are distinct terms', () {
      final a = intTerm(1);
      final b = float(1.0);
      expect(a == b, isFalse);
      expect(a.toString(), equals('1'));
      expect(b.toString(), equals('1'));
    });

    test('strings display with quotes', () {
      expect(string('hello world').toString(), equals('"hello world"'));
    });

    test('exact display is a superset of f64 output', () {
      expect(exact('20.180').toString(), equals('20.18'));
      expect(exact('2.54').toString(), equals('2.54'));
      expect(exact('0.3048').toString(), equals('0.3048'));
      expect(exact('100').toString(), equals('100'));
      expect(exact('6.62607015e-34').toString(),
          equals('0.000000000000000000000000000000000662607015'));
      expect(exact('6.02214076e23').toString(),
          equals('602214076000000000000000'));
      const pi = '3.141592653589793238462643383279502884197';
      expect(exact(pi).toString(), equals(pi));
    });

    test('fresh variables have distinct ids', () {
      final x = freshVar('X');
      final y = freshVar('X');
      expect(x.id == y.id, isFalse);
      expect(x == y, isFalse);
    });

    test('compound displays in functional form', () {
      final t = compound('father', [atom('homer'), atom('bart')]);
      expect(t.toString(), equals('father(homer, bart)'));
    });

    test('logic list uses cons cell encoding', () {
      final l = logicList([atom('a'), atom('b')]);
      expect(l.toString(), equals('.(a, .(b, []))'));
    });
  });

  group('unify', () {
    test('two identical atoms succeed without new bindings', () {
      final s = unify(atom('a'), atom('a'), Substitution.empty());
      expect(s, equals(Substitution.empty()));
    });

    test('two different atoms fail', () {
      expect(unify(atom('a'), atom('b'), Substitution.empty()), isNull);
    });

    test('variable with atom binds it', () {
      final x = freshVar('X');
      final s = unify(VarTerm(x), atom('homer'), Substitution.empty());
      expect(s, isNotNull);
      expect(s!.walkVar(x), equals(atom('homer')));
    });

    test('compound unifies argument pairs', () {
      final x = freshVar('X');
      final query = compound('father', [atom('homer'), VarTerm(x)]);
      final fact = compound('father', [atom('homer'), atom('bart')]);
      final s = unify(query, fact, Substitution.empty());
      expect(s, isNotNull);
      expect(s!.walkVar(x), equals(atom('bart')));
    });

    test('fails on mismatched functor', () {
      final a = compound('p', [atom('x')]);
      final b = compound('q', [atom('x')]);
      expect(unify(a, b, Substitution.empty()), isNull);
    });

    test('fails on mismatched arity', () {
      final a = compound('p', [atom('x')]);
      final b = compound('p', [atom('x'), atom('y')]);
      expect(unify(a, b, Substitution.empty()), isNull);
    });

    test('int and float do not unify', () {
      expect(unify(intTerm(1), float(1.0), Substitution.empty()), isNull);
    });

    test('occurs check prevents cyclic binding', () {
      final x = freshVar('X');
      final cyclic = compound('f', [VarTerm(x)]);
      expect(unify(VarTerm(x), cyclic, Substitution.empty()), isNull);
    });

    test('two variables become equal', () {
      final x = freshVar('X');
      final y = freshVar('Y');
      final s = unify(VarTerm(x), VarTerm(y), Substitution.empty());
      expect(s, isNotNull);
      expect(s!.walkVar(x), equals(s.walkVar(y)));
    });
  });

  group('substitution', () {
    test('extend does not mutate original', () {
      final s0 = Substitution.empty();
      final s1 = s0.extend(0, atom('a'));
      expect(s0.isEmpty, isTrue);
      expect(s1.length, equals(1));
    });

    test('walk through chained bindings reaches root', () {
      final x = freshVar('X');
      final y = freshVar('Y');
      final s = Substitution.empty()
          .extend(x.id, VarTerm(y))
          .extend(y.id, atom('homer'));
      expect(s.walkVar(x), equals(atom('homer')));
    });
  });
}
