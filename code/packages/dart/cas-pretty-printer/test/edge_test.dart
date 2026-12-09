/// Edge tests: uncovered table arms, dialect corners, box
/// geometry, float pins, and value semantics.
library;

import 'package:coding_adventures_cas_pretty_printer/cas_pretty_printer.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;
import 'package:test/test.dart';

String macsyma(sir.IRNode node) => pretty(node, const MacsymaDialect());

/// A Macsyma dialect whose rationals render slashless, covering
/// the walker's no-slash rational path (unreachable with the
/// stock `$numer/$denom` spelling).
class _NoSlashDialect extends MacsymaDialect {
  const _NoSlashDialect();

  @override
  String formatRational(int numer, int denom) => 'RAT';
}

void main() {
  group('edges', () {
    test('dialect names', () {
      expect(const MacsymaDialect().name(), equals('macsyma'));
      expect(const MapleDialect().name(), equals('maple'));
      expect(const MathematicaDialect().name(), equals('mathematica'));
      expect(const LispDialect().name(), equals('lisp'));
    });

    test('default tables answer every head', () {
      expect(defaultBinaryOp('Mul'), equals('*'));
      expect(defaultBinaryOp('Nope'), isNull);
      expect(defaultUnaryOp('Neg'), equals('-'));
      expect(defaultUnaryOp('Nope'), isNull);
      expect(defaultFunctionName('Sin'), equals('sin'));
      expect(defaultFunctionName('Nope'), equals('Nope'));
      expect(defaultPrecedence('Add'), equals(precAdd));
      expect(defaultPrecedence('Nope'), equals(precCall));
      expect(precOr, equals(10));
      expect(precAnd, equals(20));
      expect(precNot, equals(25));
      expect(precCmp, equals(30));
      expect(precAdd, equals(40));
      expect(precMul, equals(50));
      expect(precNeg, equals(55));
      expect(precPow, equals(60));
      expect(precCall, equals(70));
      expect(precAtom, equals(100));
    });

    test('default function name table sweep', () {
      final cases = {
        'Sin': 'sin',
        'Cos': 'cos',
        'Tan': 'tan',
        'Exp': 'exp',
        'Log': 'log',
        'Sqrt': 'sqrt',
        'Abs': 'abs',
        'Asin': 'asin',
        'Acos': 'acos',
        'Atan': 'atan',
        'Sinh': 'sinh',
        'Cosh': 'cosh',
        'Tanh': 'tanh',
        'Asinh': 'asinh',
        'Acosh': 'acosh',
        'Atanh': 'atanh',
        'D': 'diff',
        'Integrate': 'integrate',
        'Simplify': 'simplify',
        'Expand': 'expand',
        'Factor': 'factor',
        'Subst': 'subst',
        'Solve': 'solve',
        'Limit': 'limit',
        'Taylor': 'taylor',
        'Length': 'length',
        'First': 'first',
        'Rest': 'rest',
        'Map': 'map',
        'Apply': 'apply',
      };
      cases.forEach((head, expected) {
        expect(defaultFunctionName(head), equals(expected), reason: head);
        // And end to end through the walker.
        expect(macsyma(sir.apply(sir.sym(head), [sir.sym('x')])),
            equals('$expected(x)'),
            reason: head);
      });
    });

    test('less equal and greater equal render', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      expect(
          macsyma(sir.apply(sir.sym(sir.lessEqual), [a, b])), equals('a <= b'));
      expect(macsyma(sir.apply(sir.sym(sir.greaterEqual), [a, b])),
          equals('a >= b'));
    });

    test('logical not renders per dialect', () {
      final a = sir.sym('a');
      expect(macsyma(sir.apply(sir.sym(sir.not), [a])), equals('not a'));
      expect(
          pretty(sir.apply(sir.sym(sir.not), [a]), const MathematicaDialect()),
          equals('!a'));
    });

    test('one arg operators fall back to call form', () {
      final x = sir.sym('x');
      expect(macsyma(sir.apply(sir.sym(sir.add), [x])), equals('Add(x)'));
      expect(macsyma(sir.apply(sir.sym(sir.mul), [x])), equals('Mul(x)'));
    });

    test('three arg mul without leading minus one stays flat', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      final c = sir.sym('c');
      expect(macsyma(sir.apply(sir.sym(sir.mul), [a, b, c])), equals('a*b*c'));
    });

    test('add of non negated apply stays addition', () {
      final x = sir.sym('x');
      final y = sir.sym('y');
      final z = sir.sym('z');
      final expr = sir.apply(sir.sym(sir.add), [
        x,
        sir.apply(sir.sym(sir.mul), [y, z])
      ]);
      expect(macsyma(expr), equals('x + y*z'));
    });

    test('add of multi arg neg is not sugar', () {
      final x = sir.sym('x');
      final expr = sir.apply(sir.sym(sir.add), [
        x,
        sir.apply(sir.sym(sir.neg), [sir.sym('y'), sir.sym('z')])
      ]);
      expect(macsyma(expr), equals('x + Neg(y, z)'));
    });

    test('add of positive literal stays addition', () {
      final y = sir.sym('y');
      final expr = sir.apply(sir.sym(sir.add), [sir.intNode(5), y]);
      expect(macsyma(expr), equals('5 + y'));
    });

    test('mul of non inv non neg apply stays product', () {
      final x = sir.sym('x');
      final expr = sir.apply(sir.sym(sir.mul), [
        x,
        sir.apply(sir.sym(sir.sin), [sir.sym('y')])
      ]);
      expect(macsyma(expr), equals('x*sin(y)'));
    });

    test('mul of multi arg apply stays product', () {
      final x = sir.sym('x');
      final expr = sir.apply(sir.sym(sir.mul), [
        x,
        sir.apply(sir.sym(sir.add), [sir.sym('a'), sir.sym('b')])
      ]);
      expect(macsyma(expr), equals('x*(a + b)'));
    });

    test('non symbol head renders generically', () {
      final head = sir.apply(sir.sym(sir.add), [sir.sym('x'), sir.intNode(1)]);
      final expr = sir.apply(head, [sir.sym('y')]);
      expect(macsyma(expr), equals('(x + 1)(y)'));
    });

    test('negative rational renders and parenthesises', () {
      expect(macsyma(sir.RationalNode(-1, 2)), equals('-1/2'));
      final expr =
          sir.apply(sir.sym(sir.mul), [sir.RationalNode(-1, 2), sir.sym('x')]);
      expect(macsyma(expr), equals('(-1/2)*x'));
    });

    test('positive rational parenthesises in tight contexts', () {
      final expr =
          sir.apply(sir.sym(sir.mul), [sir.RationalNode(1, 2), sir.sym('x')]);
      expect(macsyma(expr), equals('(1/2)*x'));
    });

    test('slashless rational takes the no wrap path', () {
      expect(pretty(sir.RationalNode(1, 2), const _NoSlashDialect()),
          equals('RAT'));
    });

    test('float pins', () {
      expect(macsyma(sir.flt(1.5)), equals('1.5'));
      expect(macsyma(sir.flt(2.5)), equals('2.5'));
      expect(macsyma(sir.flt(-0.5)), equals('-0.5'));
      expect(macsyma(sir.flt(100.25)), equals('100.25'));
      expect(macsyma(sir.flt(0.1 + 0.2)), equals('0.30000000000000004'));
      final expr = sir.apply(sir.sym(sir.pow), [sir.intNode(2), sir.flt(-1.5)]);
      expect(macsyma(expr), equals('2^(-1.5)'));
    });

    test('extreme integers render', () {
      expect(macsyma(sir.intNode(9223372036854775807)),
          equals('9223372036854775807'));
      expect(macsyma(sir.intNode(-9223372036854775808)),
          equals('-9223372036854775808'));
    });

    test('lisp dialect renders prefix through the walker', () {
      const lisp = LispDialect();
      expect(pretty(sir.intNode(5), lisp), equals('5'));
      expect(pretty(sir.RationalNode(3, 4), lisp), equals('3/4'));
      expect(pretty(sir.flt(2.5), lisp), equals('2.5'));
      expect(pretty(sir.strNode('hi'), lisp), equals('"hi"'));
      expect(pretty(sir.sym('x'), lisp), equals('x'));
      expect(
          pretty(sir.apply(sir.sym(sir.add), [sir.sym('x'), sir.intNode(1)]),
              lisp),
          equals('Add(x, 1)'));
      expect(pretty(sir.apply(sir.sym(sir.neg), [sir.sym('x')]), lisp),
          equals('Neg(x)'));
      expect(pretty(sir.apply(sir.sym(sir.list), [sir.intNode(1)]), lisp),
          equals('(1)'));
      expect(lisp.precedence(sir.add), equals(precAdd));
      expect(lisp.isRightAssociative(sir.pow), isFalse);
    });

    test('maple leaves render', () {
      const maple = MapleDialect();
      expect(pretty(sir.RationalNode(1, 3), maple), equals('1/3'));
      expect(pretty(sir.flt(2.5), maple), equals('2.5'));
      expect(pretty(sir.strNode('hi'), maple), equals('"hi"'));
      expect(pretty(sir.apply(sir.sym(sir.neg), [sir.sym('x')]), maple),
          equals('-x'));
    });

    test('mathematica leaves render', () {
      const mma = MathematicaDialect();
      expect(pretty(sir.RationalNode(1, 3), mma), equals('1/3'));
      expect(pretty(sir.flt(2.5), mma), equals('2.5'));
      expect(pretty(sir.strNode('hi'), mma), equals('"hi"'));
      expect(pretty(sir.apply(sir.sym(sir.neg), [sir.sym('x')]), mma),
          equals('-x'));
    });

    test('registering twice overwrites', () {
      registerHeadFormatter('OverwriteProbe', (node, dialect, fmt) => 'ONE');
      registerHeadFormatter('OverwriteProbe', (node, dialect, fmt) => 'TWO');
      final out = macsyma(sir.apply(sir.sym('OverwriteProbe'), []));
      unregisterHeadFormatter('OverwriteProbe');
      expect(out, equals('TWO'));
    });

    test('unregistering an unknown head is a no op', () {
      unregisterHeadFormatter('NeverRegisteredHead');
      expect(macsyma(sir.apply(sir.sym('NeverRegisteredHead'), [])),
          equals('NeverRegisteredHead()'));
    });

    test('empty boxes', () {
      expect(hbox([], ', ').render(), equals(''));
      expect(vbox([]).render(), equals(''));
      final empty = LayoutBox([], 0);
      expect(empty.width(), equals(0));
      expect(empty.height(), equals(0));
      expect(empty.render(), equals(''));
    });

    test('box equality and hash', () {
      final a = LayoutBox(['xy'], 0);
      expect(a, equals(LayoutBox(['xy'], 0)));
      expect(a.hashCode, equals(LayoutBox(['xy'], 0).hashCode));
      expect(a, isNot(equals(LayoutBox(['xy', 'z'], 0))));
      expect(a, isNot(equals(LayoutBox(['xz'], 0))));
      expect(a, isNot(equals(LayoutBox(['xy'], 1))));
      expect(a == 'xy', isFalse);
      expect(a.toString(), contains('xy'));
    });

    test('pad width at or under width clones unchanged', () {
      final b = atom('xy');
      expect(b.padWidth(2, Align.center).lines, equals(['xy']));
      expect(b.padWidth(1, Align.left).lines, equals(['xy']));
    });

    test('pretty2d leaves render inline', () {
      const d = MacsymaDialect();
      expect(pretty2d(sir.intNode(7), d), equals('7'));
      expect(pretty2d(sir.RationalNode(1, 3), d), equals('1/3'));
      expect(pretty2d(sir.flt(2.5), d), equals('2.5'));
      expect(pretty2d(sir.strNode('hi'), d), equals('"hi"'));
      expect(pretty2d(sir.sym('x'), d), equals('x'));
    });

    test('pretty2d direct neg and sub', () {
      const d = MacsymaDialect();
      expect(pretty2d(sir.apply(sir.sym(sir.neg), [sir.sym('x')]), d),
          equals('-x'));
      expect(
          pretty2d(
              sir.apply(sir.sym(sir.sub), [sir.sym('x'), sir.sym('y')]), d),
          equals('x - y'));
    });

    test('pretty2d neg of tall box prefixes every row', () {
      const d = MacsymaDialect();
      final frac =
          sir.apply(sir.sym(sir.div), [sir.intNode(1), sir.intNode(2)]);
      final expr = sir.apply(sir.sym(sir.neg), [frac]);
      expect(pretty2d(expr, d), equals('  1 \n-───\n  2 '));
    });

    test('pretty2d sqrt of tall box marks the baseline row', () {
      const d = MacsymaDialect();
      final frac =
          sir.apply(sir.sym(sir.div), [sir.intNode(1), sir.intNode(2)]);
      final expr = sir.apply(sir.sym(sir.sqrt), [frac]);
      expect(pretty2d(expr, d),
          equals('  ┌─────┐\n  │  1  │\n√ │ ─── │\n  │  2  │'));
    });

    test('pretty2d single element list', () {
      const d = MacsymaDialect();
      expect(pretty2d(sir.apply(sir.sym(sir.list), [sir.sym('x')]), d),
          equals('[x]'));
    });

    test('pretty2d wrong arity falls back to linear call', () {
      const d = MacsymaDialect();
      expect(pretty2d(sir.apply(sir.sym(sir.add), [sir.sym('x')]), d),
          equals('Add(x)'));
      expect(pretty2d(sir.apply(sir.sym(sir.sub), [sir.sym('x')]), d),
          equals('Sub(x)'));
      expect(pretty2d(sir.apply(sir.sym(sir.mul), [sir.sym('x')]), d),
          equals('Mul(x)'));
      expect(pretty2d(sir.apply(sir.sym(sir.div), [sir.sym('x')]), d),
          equals('Div(x)'));
      expect(pretty2d(sir.apply(sir.sym(sir.pow), [sir.sym('x')]), d),
          equals('Pow(x)'));
      expect(
          pretty2d(
              sir.apply(sir.sym(sir.neg), [sir.sym('x'), sir.sym('y')]), d),
          equals('Neg(x, y)'));
      expect(pretty2d(sir.apply(sir.sym(sir.sqrt), []), d), equals('sqrt()'));
    });
  });
}
