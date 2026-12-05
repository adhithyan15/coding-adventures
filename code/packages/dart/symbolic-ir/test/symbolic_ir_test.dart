/// Port of the reference `symbolic-ir` suite (25 tests).
library;

import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart';
import 'package:test/test.dart';

void main() {
  group('rational', () {
    test('reduces fraction', () {
      expect(IRNode.rational(2, 4), equals(const RationalNode(1, 2)));
    });

    test('collapses to integer when denom one after reduction', () {
      expect(IRNode.rational(6, 3), equals(const IntegerNode(2)));
      expect(IRNode.rational(10, 5), equals(const IntegerNode(2)));
    });

    test('normalises negative denominator', () {
      // Sign must end up in numerator.
      expect(IRNode.rational(1, -2), equals(const RationalNode(-1, 2)));
      expect(IRNode.rational(-3, -4), equals(const RationalNode(3, 4)));
    });

    test('keeps numerator zero', () {
      // 0/anything == 0 (integer zero).
      expect(IRNode.rational(0, 5), equals(const IntegerNode(0)));
    });

    test('reciprocal hyperbolic heads are first class constants', () {
      expect(sym(coth), equals(const SymbolNode('Coth')));
      expect(sym(sech), equals(const SymbolNode('Sech')));
      expect(sym(csch), equals(const SymbolNode('Csch')));
    });

    test('panics on zero denominator', () {
      expect(
          () => IRNode.rational(1, 0),
          throwsA(isA<StateError>().having((e) => e.message, 'message',
              contains('denominator cannot be zero'))));
    });
  });

  group('equality', () {
    test('symbol equality is case sensitive', () {
      expect(sym('x'), equals(sym('x')));
      expect(sym('x') == sym('X'), isFalse);
    });

    test('integer equality', () {
      expect(intNode(42), equals(intNode(42)));
      expect(intNode(1) == intNode(2), isFalse);
    });

    test('float equality uses bit pattern', () {
      expect(flt(1.0), equals(flt(1.0)));
      expect(flt(1.0) == flt(2.0), isFalse);
      // NaN: two NaNs with the same bit pattern compare equal.
      final nan = flt(double.nan);
      expect(nan, equals(flt(double.nan)));
    });

    test('different variants are not equal', () {
      expect(intNode(1) == flt(1.0), isFalse);
      expect(sym('1') == intNode(1), isFalse);
    });

    test('equal nodes have equal hashes', () {
      expect(sym('x').hashCode, equals(sym('x').hashCode));
      expect(intNode(7).hashCode, equals(intNode(7).hashCode));
      expect(flt(2.5).hashCode, equals(flt(2.5).hashCode));
      expect(rat(1, 2).hashCode, equals(rat(1, 2).hashCode));
    });
  });

  group('display', () {
    test('symbol', () {
      expect(sym('x').toString(), equals('x'));
    });

    test('integer', () {
      expect(intNode(-7).toString(), equals('-7'));
    });

    test('rational', () {
      expect(rat(1, 3).toString(), equals('1/3'));
    });

    test('float', () {
      // Rust's {:?} for 1.5 gives "1.5".
      expect(flt(1.5).toString(), equals('1.5'));
    });

    test('str node', () {
      expect(strNode('hello').toString(), equals('"hello"'));
    });

    test('apply', () {
      final e = apply(sym(add), [sym('x'), intNode(1)]);
      expect(e.toString(), equals('Add(x, 1)'));
    });

    test('nested apply', () {
      // Pow(x, 2)
      final e = apply(sym(pow), [sym('x'), intNode(2)]);
      expect(e.toString(), equals('Pow(x, 2)'));
    });
  });

  group('heads', () {
    test('standard heads are the expected strings', () {
      expect(add, equals('Add'));
      expect(mul, equals('Mul'));
      expect(pow, equals('Pow'));
      expect(sin, equals('Sin'));
      expect(define, equals('Define'));
    });
  });

  group('constructors', () {
    test('sym builds symbol', () {
      expect(sym('Pi'), equals(const SymbolNode('Pi')));
    });

    test('apply builds apply node', () {
      final e = apply(sym(add), [intNode(1), intNode(2)]);
      if (e is! ApplyNode) {
        fail('expected Apply, got $e');
      }
      expect(e.apply.head, equals(sym(add)));
      expect(e.apply.args.length, equals(2));
    });

    test('apply zero args', () {
      final e = apply(sym('True'), []);
      if (e is! ApplyNode) {
        fail('expected Apply, got $e');
      }
      expect(e.apply.args, isEmpty);
    });
  });

  group('gcd', () {
    test('basic', () {
      // Behavioral pins through rational (gcd itself is private):
      // gcd(12, 8) = 4, gcd(7, 3) = 1, gcd(0, 5) = 5. The (5, 0)
      // case is unreachable behaviorally: rational asserts a nonzero
      // denominator before gcd ever sees it.
      expect(IRNode.rational(12, 8), equals(const RationalNode(3, 2)));
      expect(IRNode.rational(7, 3), equals(const RationalNode(7, 3)));
      expect(IRNode.rational(0, 5), equals(const IntegerNode(0)));
    });
  });

  group('value semantics', () {
    test('clone works for all variants', () {
      // Nodes are immutable values: fresh constructions compare
      // equal, which is what the reference's clone round-trip pins.
      final nodes = <IRNode>[
        sym('x'),
        intNode(42),
        rat(1, 3),
        flt(2.71),
        strNode('test'),
        apply(sym(add), [intNode(1), intNode(2)]),
      ];
      final copies = <IRNode>[
        sym('x'),
        intNode(42),
        rat(1, 3),
        flt(2.71),
        strNode('test'),
        apply(sym(add), [intNode(1), intNode(2)]),
      ];
      for (var i = 0; i < nodes.length; i++) {
        expect(nodes[i], equals(copies[i]));
      }
    });

    test('irnode usable as map key', () {
      final m = <IRNode, int>{};
      m[sym('x')] = 1;
      m[sym('y')] = 2;
      expect(m[sym('x')], equals(1));
      expect(m[sym('y')], equals(2));
    });
  });
}
