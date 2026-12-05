/// Coverage-closing extras: error shapes, number/string edges,
/// depth accounting, and value semantics.
library;

import 'package:coding_adventures_bounded_json/bounded_json.dart';
import 'package:test/test.dart';

void main() {
  group('errors', () {
    test('error display and accessors', () {
      try {
        parse('{bad}');
        fail('expected JsonError');
      } on JsonError catch (e) {
        expect(e.kind, equals(JsonErrorKind.unexpectedToken));
        expect(e.offset, equals(1));
        expect(e.toString(), equals('json parse UnexpectedToken at byte 1'));
      }
    });

    test('error equality', () {
      const a = JsonError(JsonErrorKind.depthLimit, 3);
      const b = JsonError(JsonErrorKind.depthLimit, 3);
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a == const JsonError(JsonErrorKind.depthLimit, 4), isFalse);
      expect(a == const JsonError(JsonErrorKind.trailingData, 3), isFalse);
      expect(a == 'x', isFalse);
      const s1 = JsonSerializeError(JsonSerializeErrorKind.depthLimit);
      const s2 = JsonSerializeError(JsonSerializeErrorKind.depthLimit);
      expect(s1, equals(s2));
      expect(s1.hashCode, equals(s2.hashCode));
      expect(
          s1 ==
              const JsonSerializeError(JsonSerializeErrorKind.nonFiniteNumber),
          isFalse);
      expect(s1 == 'x', isFalse);
      expect(s1.kind, equals(JsonSerializeErrorKind.depthLimit));
      expect(s1.toString(), equals('json serialization DepthLimit'));
    });

    test('error kind labels', () {
      expect(JsonErrorKind.unexpectedEnd.label, equals('UnexpectedEnd'));
      expect(JsonErrorKind.unexpectedToken.label, equals('UnexpectedToken'));
      expect(JsonErrorKind.invalidString.label, equals('InvalidString'));
      expect(JsonErrorKind.invalidNumber.label, equals('InvalidNumber'));
      expect(JsonErrorKind.depthLimit.label, equals('DepthLimit'));
      expect(JsonErrorKind.trailingData.label, equals('TrailingData'));
      expect(JsonSerializeErrorKind.nonFiniteNumber.label,
          equals('NonFiniteNumber'));
    });

    test('offsets point at the failure', () {
      try {
        parse('[1, x]');
        fail('expected JsonError');
      } on JsonError catch (e) {
        expect(e.kind, equals(JsonErrorKind.unexpectedToken));
        expect(e.offset, equals(4));
      }
      try {
        parse('{"a" 1}');
        fail('expected JsonError');
      } on JsonError catch (e) {
        expect(e.kind, equals(JsonErrorKind.unexpectedToken));
        expect(e.offset, equals(5));
      }
    });

    test('truncated literals distinguish end from token', () {
      try {
        parse('tru');
        fail('expected JsonError');
      } on JsonError catch (e) {
        expect(e.kind, equals(JsonErrorKind.unexpectedEnd));
      }
      try {
        parse('trail');
        fail('expected JsonError');
      } on JsonError catch (e) {
        expect(e.kind, equals(JsonErrorKind.unexpectedToken));
      }
    });

    test('default max depth is 128', () {
      expect(defaultMaxDepth, equals(128));
    });
  });

  group('numbers', () {
    test('integer edges', () {
      expect(parse('0'), equals(const NumberValue(IntegerNumber(0))));
      expect(parse('-0'), equals(const NumberValue(IntegerNumber(0))));
      expect(parse('9223372036854775807'),
          equals(const NumberValue(IntegerNumber(9223372036854775807))));
      expect(parse('-9223372036854775808'),
          equals(const NumberValue(IntegerNumber(-9223372036854775808))));
      expect(() => parse('9223372036854775808'), throwsA(isA<JsonError>()));
      expect(() => parse('-9223372036854775809'), throwsA(isA<JsonError>()));
    });

    test('float forms', () {
      expect(parse('3.14'), equals(NumberValue(FloatNumber(3.14))));
      expect(parse('1e3'), equals(NumberValue(FloatNumber(1000.0))));
      expect(parse('1E3'), equals(NumberValue(FloatNumber(1000.0))));
      expect(parse('-2.5e-3'), equals(NumberValue(FloatNumber(-0.0025))));
      expect(parse('1e+3'), equals(NumberValue(FloatNumber(1000.0))));
      expect(parse('0.5'), equals(NumberValue(FloatNumber(0.5))));
      expect(parse('-0.0'), equals(NumberValue(FloatNumber(-0.0))));
    });

    test('float overflow and underflow', () {
      expect(() => parse('1e9999'), throwsA(isA<JsonError>()));
      expect(() => parse('-1e9999'), throwsA(isA<JsonError>()));
      expect(parse('1e-9999'), equals(const NumberValue(FloatNumber(0.0))));
    });

    test('bad exponents', () {
      for (final bad in [
        '1e',
        '1e+',
        '1e-',
        '1E',
        '1.',
        '1.x',
        '--1',
        '1..2'
      ]) {
        expect(() => parse(bad), throwsA(isA<JsonError>()),
            reason: 'accepted $bad');
      }
    });

    test('tiny floats render in plain notation', () {
      expect(
          serialize(const NumberValue(FloatNumber(1e-7))), equals('0.0000001'));
      expect(
          serialize(const NumberValue(FloatNumber(1e-5))), equals('0.00001'));
    });

    test('float rendering forces point', () {
      expect(
          serialize(const NumberValue(FloatNumber(2500.0))), equals('2500.0'));
      // Rust Display never uses scientific notation.
      expect(serialize(const NumberValue(FloatNumber(1e21))),
          equals('1000000000000000000000.0'));
      expect(serialize(const NumberValue(FloatNumber(0.5))), equals('0.5'));
    });
  });

  group('strings', () {
    test('all escapes round-trip', () {
      const raw = '"a\\"b\\\\c\\/d\\b\\e\\f\\n\\r\\t"';
      // \e is invalid; everything else must decode.
      expect(() => parse(raw), throwsA(isA<JsonError>()));
      final bs = String.fromCharCode(0x08);
      final ff = String.fromCharCode(0x0C);
      final src = r'"a\"b\\c\/d\b\f\n\r\t"';
      final want = 'a' + '"' + 'b' + '\\' + 'c/d' + bs + ff + '\n\r\t';
      expect(parse(src), equals(StringValue(want)));
    });

    test('surrogate edges', () {
      expect(parse(r'"\ud83d\ude80"'), equals(const StringValue('🚀')));
      // High without low, low without high, swapped, truncated.
      for (final bad in [
        r'"\ud83d"',
        r'"\ud83dx"',
        r'"\ud83d\ud83d"',
        r'"\ude80"',
        r'"\ud83',
        r'"\u12"',
        r'"\uzzzz"',
        r'"abc\',
      ]) {
        expect(() => parse(bad), throwsA(isA<JsonError>()),
            reason: 'accepted $bad');
      }
    });

    test('unterminated string', () {
      try {
        parse('"abc');
        fail('expected JsonError');
      } on JsonError catch (e) {
        expect(e.kind, equals(JsonErrorKind.unexpectedEnd));
      }
    });

    test('control bytes rejected raw', () {
      final ctrl = String.fromCharCode(0x01);
      expect(() => parse('"a${ctrl}b"'), throwsA(isA<JsonError>()));
    });
  });

  group('structure', () {
    test('empty containers', () {
      expect(parse('{}'), equals(ObjectValue([])));
      expect(parse('[]'), equals(ArrayValue([])));
      expect(parse('{ }'), equals(ObjectValue([])));
      expect(serialize(ObjectValue([])), equals('{}'));
      expect(serialize(ArrayValue([])), equals('[]'));
    });

    test('whitespace everywhere', () {
      expect(
          parse(' \t\r\n [ 1 , 2 ] \t\r\n '),
          equals(ArrayValue([
            const NumberValue(IntegerNumber(1)),
            const NumberValue(IntegerNumber(2)),
          ])));
    });

    test('scalars at depth zero', () {
      expect(parseWithDepthLimit('1', 0),
          equals(const NumberValue(IntegerNumber(1))));
      expect(parseWithDepthLimit('"s"', 0), equals(const StringValue('s')));
      expect(parseWithDepthLimit('true', 0), equals(const BoolValue(true)));
      expect(parseWithDepthLimit('null', 0), equals(const NullValue()));
      expect(() => parseWithDepthLimit('[]', 0), throwsA(isA<JsonError>()));
      expect(() => parseWithDepthLimit('{}', 0), throwsA(isA<JsonError>()));
      expect(() => serializeWithDepthLimit(ArrayValue([]), 0),
          throwsA(isA<JsonSerializeError>()));
    });

    test('depth counting is exact', () {
      // Depth 3 value: ok at 3, fails below.
      const nested = '[[[0]]]';
      expect(parseWithDepthLimit(nested, 3), isNotNull);
      expect(() => parseWithDepthLimit(nested, 2), throwsA(isA<JsonError>()));
      // Mixed nesting counts uniformly (deepest container at 2).
      expect(parseWithDepthLimit('[{"a":[0]}]', 3), isNotNull);
      expect(() => parseWithDepthLimit('[{"a":[0]}]', 2),
          throwsA(isA<JsonError>()));
    });

    test('trailing garbage kinds', () {
      try {
        parse('[0] x');
        fail('expected JsonError');
      } on JsonError catch (e) {
        expect(e.kind, equals(JsonErrorKind.trailingData));
        expect(e.offset, equals(4));
      }
      // Trailing whitespace is fine.
      expect(parse('[0]  \n'), isNotNull);
    });

    test('value equality arms', () {
      expect(
          ObjectValue([('a', const NumberValue(IntegerNumber(1)))]) ==
              ObjectValue([('a', const NumberValue(IntegerNumber(2)))]),
          isFalse);
      expect(
          ObjectValue([('a', const NumberValue(IntegerNumber(1)))]) ==
              ObjectValue([('b', const NumberValue(IntegerNumber(1)))]),
          isFalse);
      expect(
          ArrayValue([const NullValue()]) ==
              ArrayValue([const BoolValue(true)]),
          isFalse);
      expect(
          const NumberValue(IntegerNumber(1)) ==
              const NumberValue(FloatNumber(1.0)),
          isFalse);
      expect(const IntegerNumber(1) == const IntegerNumber(2), isFalse);
      expect(const FloatNumber(1.0) == const FloatNumber(2.0), isFalse);
      expect(const StringValue('a') == const StringValue('b'), isFalse);
      expect(const BoolValue(true) == const BoolValue(false), isFalse);
      expect(const NumberValue(IntegerNumber(1)) == const NullValue(), isFalse);
      expect(const NullValue() == 'null', isFalse);
    });

    test('hash codes', () {
      expect(ObjectValue([]).hashCode, equals(ObjectValue([]).hashCode));
      expect(ArrayValue([]).hashCode, equals(ArrayValue([]).hashCode));
      expect(const StringValue('a').hashCode,
          equals(const StringValue('a').hashCode));
      expect(const NumberValue(IntegerNumber(1)).hashCode,
          equals(const NumberValue(IntegerNumber(1)).hashCode));
      expect(const BoolValue(true).hashCode,
          equals(const BoolValue(true).hashCode));
      expect(const NullValue().hashCode, equals(const NullValue().hashCode));
      expect(const IntegerNumber(1).hashCode,
          equals(const IntegerNumber(1).hashCode));
      expect(const FloatNumber(1.0).hashCode,
          equals(const FloatNumber(1.0).hashCode));
    });
  });
}
