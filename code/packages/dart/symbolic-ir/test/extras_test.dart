/// Coverage-closing extras: rational corners (including min-int64
/// release parity), float bit-edges, all head constants, and
/// structural checks.
library;

import 'dart:typed_data';

import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart';
import 'package:test/test.dart';

const _minInt64 = -0x7FFFFFFFFFFFFFFF - 1;
const _maxInt64 = 0x7FFFFFFFFFFFFFFF;

double bitsToDouble(int bits) {
  final u = Uint64List(1);
  u[0] = bits;
  return Float64List.view(u.buffer)[0];
}

void main() {
  group('rational corners', () {
    test('sign and collapse edges', () {
      expect(IRNode.rational(0, -5), equals(const IntegerNode(0)));
      expect(IRNode.rational(-6, 3), equals(const IntegerNode(-2)));
      expect(IRNode.rational(4, -6), equals(const RationalNode(-2, 3)));
      expect(IRNode.rational(7, 7), equals(const IntegerNode(1)));
      expect(IRNode.rational(-7, 7), equals(const IntegerNode(-1)));
      expect(IRNode.rational(13, 13), equals(const IntegerNode(1)));
    });

    test('min int64 matches release wrapping', () {
      // Debug-mode Rust panics negating min-int64; release wraps.
      // Dart always wraps, so the port matches release exactly.
      expect(IRNode.rational(_minInt64, 1), equals(IntegerNode(_minInt64)));
      expect(
          IRNode.rational(_minInt64, 2), equals(IntegerNode(_minInt64 ~/ 2)));
      expect(
          IRNode.rational(1, _minInt64), equals(RationalNode(-1, _minInt64)));
      expect(
          IRNode.rational(_minInt64, _minInt64), equals(const IntegerNode(1)));
      expect(IRNode.rational(0, _minInt64), equals(const IntegerNode(0)));
      expect(
          IRNode.rational(_maxInt64, _maxInt64), equals(const IntegerNode(1)));
    });

    test('zero denominator message is exact', () {
      try {
        IRNode.rational(1, 0);
        fail('expected a StateError');
      } on StateError catch (e) {
        expect(
            e.message, equals('IRNode::rational: denominator cannot be zero'));
      }
    });

    test('direct construction bypasses normalization', () {
      // Specified: tuple fields are public for matching; only the
      // constructor normalizes.
      const raw = RationalNode(2, 4);
      expect(raw.toString(), equals('2/4'));
      expect(raw == const RationalNode(1, 2), isFalse);
    });
  });

  group('float bits', () {
    test('zero signs differ', () {
      expect(flt(0.0) == flt(-0.0), isFalse);
      expect(flt(-0.0).toString(), equals('-0.0'));
      expect(flt(0.0).toString(), equals('0.0'));
    });

    test('distinct nan payloads differ', () {
      final nan1 = flt(bitsToDouble(0x7FF8000000000000));
      final nan2 = flt(bitsToDouble(0x7FF8000000000001));
      expect(nan1, equals(flt(bitsToDouble(0x7FF8000000000000))));
      expect(nan1.hashCode,
          equals(flt(bitsToDouble(0x7FF8000000000000)).hashCode));
      expect(nan1 == nan2, isFalse);
      expect(nan2, equals(flt(bitsToDouble(0x7FF8000000000001))));
    });

    test('specials render rust style', () {
      expect(flt(double.infinity).toString(), equals('inf'));
      expect(flt(double.negativeInfinity).toString(), equals('-inf'));
      expect(flt(double.nan).toString(), equals('NaN'));
    });

    test('scientific magnitudes', () {
      expect(flt(1e21).toString(), equals('1e21'));
      expect(flt(1e-7).toString(), equals('1e-7'));
      expect(flt(-2.5e100).toString(), equals('-2.5e100'));
      expect(flt(1.5e-320).toString(), equals('1.5e-320'));
      expect(flt(5e-324).toString(), equals('5e-324'));
    });

    test('display magnitudes', () {
      expect(flt(100.0).toString(), equals('100.0'));
      expect(flt(1e16).toString(), equals('1e16'));
      expect(flt(1e-5).toString(), equals('1e-5'));
      expect(flt(0.0001).toString(), equals('0.0001'));
      expect(flt(1234567890123456.0).toString(), equals('1234567890123456.0'));
      expect(flt(1.0 / 3.0).toString(), equals('0.3333333333333333'));
    });
  });

  group('heads', () {
    test('all constants', () {
      expect([add, sub, mul, div, pow, neg, inv],
          equals(['Add', 'Sub', 'Mul', 'Div', 'Pow', 'Neg', 'Inv']));
      expect(
          [exp, log, sin, cos, tan, sqrt, atan, asin, acos],
          equals([
            'Exp',
            'Log',
            'Sin',
            'Cos',
            'Tan',
            'Sqrt',
            'Atan',
            'Asin',
            'Acos'
          ]));
      expect(
          [sinh, cosh, tanh, asinh, acosh, atanh, coth, sech, csch],
          equals([
            'Sinh',
            'Cosh',
            'Tanh',
            'Asinh',
            'Acosh',
            'Atanh',
            'Coth',
            'Sech',
            'Csch'
          ]));
      expect([d, integrate], equals(['D', 'Integrate']));
      expect(
          [equal, notEqual, less, greater, lessEqual, greaterEqual],
          equals([
            'Equal',
            'NotEqual',
            'Less',
            'Greater',
            'LessEqual',
            'GreaterEqual'
          ]));
      expect([and, or, not, if_], equals(['And', 'Or', 'Not', 'If']));
      expect([list, assign, define, rule],
          equals(['List', 'Assign', 'Define', 'Rule']));
      expect(
          [
            legendreP,
            legendreQ,
            besselJ,
            besselY,
            hermiteH,
            hermiteH2,
            chebyshevT,
            chebyshevU
          ],
          equals([
            'LegendreP',
            'LegendreQ',
            'BesselJ',
            'BesselY',
            'HermiteH',
            'HermiteH2',
            'ChebyshevT',
            'ChebyshevU'
          ]));
    });
  });

  group('structure', () {
    test('apply shares nothing with the caller list', () {
      final args = [intNode(1)];
      final node = apply(sym(add), args);
      args.add(intNode(2));
      final applyNode = node as ApplyNode;
      expect(applyNode.apply.args.length, equals(1));
    });

    test('irapply compares and hashes', () {
      final a = IRApply(head: sym('f'), args: [intNode(1)]);
      final b = IRApply(head: sym('f'), args: [intNode(1)]);
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a.toString(), equals('f(1)'));
      expect(a == IRApply(head: sym('g'), args: [intNode(1)]), isFalse);
      expect(a == IRApply(head: sym('f'), args: [intNode(1), intNode(2)]),
          isFalse);
      expect(a == 'f(1)', isFalse);
    });

    test('apply node mismatch arms', () {
      final a = apply(sym(add), [intNode(1)]);
      final b = apply(sym(add), [intNode(1)]);
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a == apply(sym(mul), [intNode(1)]), isFalse);
      expect(a == apply(sym(add), [intNode(2)]), isFalse);
      expect(a == apply(sym(add), []), isFalse);
      expect(a == sym(add), isFalse);
    });

    test('empty apply renders bare', () {
      expect(apply(sym('True'), []).toString(), equals('True()'));
    });

    test('str never escapes', () {
      expect(strNode('a"b').toString(), equals('"a"b"'));
      expect(strNode('').toString(), equals('""'));
    });

    test('integer extremes render', () {
      expect(intNode(_minInt64).toString(), equals('-9223372036854775808'));
      expect(intNode(_maxInt64).toString(), equals('9223372036854775807'));
    });

    test('constructors build variants', () {
      expect(sym('x'), isA<SymbolNode>());
      expect(intNode(1), isA<IntegerNode>());
      expect(rat(1, 2), isA<RationalNode>());
      expect(flt(1.0), isA<FloatNode>());
      expect(strNode('s'), isA<StrNode>());
    });
  });
}
