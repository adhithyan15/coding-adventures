/// Port of the reference `bounded-json` suite (10 tests).
library;

import 'package:coding_adventures_bounded_json/bounded_json.dart';
import 'package:test/test.dart';

void main() {
  group('serialize', () {
    test('every value shape and duplicate members', () {
      final value = ObjectValue([
        ('a', const NumberValue(IntegerNumber(1))),
        ('a', const NumberValue(FloatNumber(-2500.0))),
        (
          'v',
          ArrayValue([
            const BoolValue(true),
            const BoolValue(false),
            const NullValue(),
            const StringValue('x'),
          ])
        ),
      ]);

      final encoded = serialize(value);
      expect(encoded, equals(r'{"a":1,"a":-2500.0,"v":[true,false,null,"x"]}'));
      expect(parse(encoded), equals(value));
    });

    test('escapes controls and preserves unicode', () {
      final value = StringValue('quote " slash \\ / controls ' +
          String.fromCharCode(0) +
          String.fromCharCode(0x08) +
          String.fromCharCode(0x0C) +
          '\n\r\t café λ 🚀');
      final encoded = serialize(value);

      expect(encoded,
          equals(r'"quote \" slash \\ / controls \u0000\b\f\n\r\t café λ 🚀"'));
      expect(parse(encoded), equals(value));
    });

    test('rejects non-finite numbers without value text', () {
      for (final value in [
        double.nan,
        double.infinity,
        double.negativeInfinity
      ]) {
        try {
          serialize(NumberValue(FloatNumber(value)));
          fail('expected JsonSerializeError');
        } on JsonSerializeError catch (e) {
          expect(e.kind, equals(JsonSerializeErrorKind.nonFiniteNumber));
          final rendered = e.toString();
          expect(rendered.contains('NaN'), isFalse);
          expect(rendered.contains('inf'), isFalse);
        }
      }
    });

    test('depth limit matches parser depth limit', () {
      final value = ArrayValue([
        ArrayValue([const NumberValue(IntegerNumber(0))])
      ]);
      try {
        serializeWithDepthLimit(value, 1);
        fail('expected JsonSerializeError');
      } on JsonSerializeError catch (e) {
        expect(e.kind, equals(JsonSerializeErrorKind.depthLimit));
      }
      final encoded = serializeWithDepthLimit(value, 2);
      expect(parseWithDepthLimit(encoded, 2), equals(value));
      expect(serializeWithDepthLimit(const NullValue(), 0), equals('null'));
    });
  });

  group('parse', () {
    test('every value shape and duplicate members', () {
      expect(
          parse(r'{"a":1,"a":-2.5e+3,"v":[true,false,null,"x"]}'),
          equals(ObjectValue([
            ('a', const NumberValue(IntegerNumber(1))),
            ('a', const NumberValue(FloatNumber(-2500.0))),
            (
              'v',
              ArrayValue([
                const BoolValue(true),
                const BoolValue(false),
                const NullValue(),
                const StringValue('x'),
              ])
            ),
          ])));
    });

    test('strings decode unicode and reject invalid sequences', () {
      expect(parse(r'"plain café \\ \" \/ \b \f \n \r \t \u03bb \ud83d\ude80"'),
          equals(StringValue('plain café \\ " / \b \f \n \r \t λ 🚀')));
      for (final invalid in [
        r'"\x"',
        r'"\ud800"',
        r'"\udc00"',
        '"line\nfeed"',
      ]) {
        try {
          parse(invalid);
          fail('accepted $invalid');
        } on JsonError catch (e) {
          expect(
              e.kind == JsonErrorKind.invalidString ||
                  e.kind == JsonErrorKind.unexpectedEnd,
              isTrue,
              reason: 'wrong kind for $invalid: ${e.kind}');
        }
      }
    });

    test('exact number grammar rejects extensions and overflow', () {
      for (final invalid in ['01', '-', '1.', '1e', '+1', 'NaN', '1e9999']) {
        expect(() => parse(invalid), throwsA(isA<JsonError>()),
            reason: 'accepted $invalid');
      }
      expect(parse('-0'), equals(const NumberValue(IntegerNumber(0))));
    });

    test('depth rejected before unbounded recursion', () {
      try {
        parseWithDepthLimit('[[[0]]]', 2);
        fail('expected JsonError');
      } on JsonError catch (e) {
        expect(e.kind, equals(JsonErrorKind.depthLimit));
      }
      expect(parseWithDepthLimit('[[0]]', 2), isNotNull);
      final hostile = '${'[' * 100000}0${']' * 100000}';
      try {
        parseWithDepthLimit(hostile, 64);
        fail('expected JsonError');
      } on JsonError catch (e) {
        expect(e.kind, equals(JsonErrorKind.depthLimit));
      }
    });

    test('malformed structure and trailing data are closed', () {
      for (final invalid in [
        '',
        '[',
        '[1,]',
        '{"a"}',
        '{"a":1,}',
        'true false'
      ]) {
        expect(() => parse(invalid), throwsA(isA<JsonError>()),
            reason: 'accepted $invalid');
      }
      try {
        parse('true false');
        fail('expected JsonError');
      } on JsonError catch (e) {
        expect(e.kind, equals(JsonErrorKind.trailingData));
      }
    });

    test('errors never copy source text', () {
      const secret = '{"access_token":"top-secret",}';
      try {
        parse(secret);
        fail('expected JsonError');
      } on JsonError catch (e) {
        final rendered = e.toString();
        expect(rendered.contains('top-secret'), isFalse);
        expect(e.offset, lessThan(secret.length));
      }
    });
  });
}
