import 'dart:math';

import 'package:coding_adventures_json_value/coding_adventures_json_value.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:test/test.dart';

void main() {
  group('JsonValue Model, Immutability & Conversions', () {
    test('Value semantics distinguish int vs double and protect ownership', () {
      const i1 = JsonNumber.integer(1);
      final d1 = JsonNumber.decimal(1.0);
      final big =
          JsonNumber.bigInteger(BigInt.parse('99999999999999999999999'));
      expect(i1 == d1, isFalse);
      expect(i1.isInteger, isTrue);
      expect(big.isInteger, isTrue);
      expect(d1.isInteger, isFalse);
      expect(i1.intValue, equals(1));
      expect(big.bigIntValue, equals(BigInt.parse('99999999999999999999999')));
      expect(d1.doubleValue, equals(1.0));
      expect(i1.toString(), equals('1'));
      expect(d1.toString(), equals('1.0'));
      expect(i1.hashCode, equals(const JsonNumber.integer(1).hashCode));
      expect(JsonNull.instance.toString(), equals('null'));
      expect(JsonNull.instance.hashCode, equals(JsonNull.instance.hashCode));
      expect(JsonBool.trueValue.toString(), equals('true'));
      expect(JsonBool.falseValue.toString(), equals('false'));
      expect(JsonBool.of(true).hashCode, equals(JsonBool.trueValue.hashCode));
      expect(const JsonString('hi').toString(), equals('hi'));
      expect(const JsonString('hi').hashCode,
          equals(const JsonString('hi').hashCode));

      final rawList = <JsonValue>[i1];
      final arr = JsonArray(rawList);
      rawList.add(d1);
      expect(arr.elements, hasLength(1));
      expect(() => arr.elements.add(d1), throwsUnsupportedError);
      expect(arr, equals(JsonArray(<JsonValue>[i1])));
      expect(arr.hashCode, equals(JsonArray(<JsonValue>[i1]).hashCode));

      final rawMap = <String, JsonValue>{'a': i1};
      final obj = JsonObject(rawMap);
      rawMap['b'] = d1;
      expect(obj.pairs, hasLength(1));
      expect(() => obj.pairs['b'] = d1, throwsUnsupportedError);
      expect(obj, equals(JsonObject(<String, JsonValue>{'a': i1})));
      expect(obj.hashCode,
          equals(JsonObject(<String, JsonValue>{'a': i1}).hashCode));
      expect(obj == JsonObject(<String, JsonValue>{'c': i1}), isFalse);

      // toNative returns fresh mutable copies
      final native = jsonValueToNative(obj) as Map<String, Object?>;
      native['x'] = 2;
      expect(obj.pairs.containsKey('x'), isFalse);

      // Decimal rejects non-finite values
      expect(
        () => JsonNumber.decimal(double.nan),
        throwsA(isA<JsonValueException>()),
      );
      expect(
        () => JsonNumber.decimal(double.infinity),
        throwsA(isA<JsonValueException>()),
      );
      expect(
        const JsonNumber.rawDecimal(double.nan).doubleValue.isNaN,
        isTrue,
      );
    });

    test('fromToken and fromAst cover valid and invalid shapes', () {
      expect(
        jsonValueFromToken(
            Token(type: 'TRUE', value: 'true', line: 1, column: 1)),
        equals(JsonBool.trueValue),
      );
      expect(
        jsonValueFromToken(
            Token(type: 'FALSE', value: 'false', line: 1, column: 1)),
        equals(JsonBool.falseValue),
      );
      expect(
        jsonValueFromToken(
            Token(type: 'NULL', value: 'null', line: 1, column: 1)),
        equals(JsonNull.instance),
      );
      expect(
        () => jsonValueFromToken(
            Token(type: 'LBRACE', value: '{', line: 1, column: 1)),
        throwsA(isA<JsonValueException>()),
      );
      expect(
        () =>
            jsonValueFromAst(ASTNode(ruleName: 'value', children: <Object>[])),
        throwsA(isA<JsonValueException>()),
      );
      expect(
        () => jsonValueFromAst(ASTNode(ruleName: 'pair', children: <Object>[])),
        throwsA(isA<JsonValueException>()),
      );
      expect(
        () => jsonValueFromAst(
          ASTNode(ruleName: 'object', children: <Object>[
            ASTNode(ruleName: 'pair', children: <Object>[
              Token(type: 'STRING', value: '"k"', line: 1, column: 1),
            ]),
          ]),
        ),
        throwsA(isA<JsonValueException>()),
      );
      expect(
        jsonValueFromAst(
          ASTNode(ruleName: 'array', children: <Object>[
            Token(type: 'NUMBER', value: '7', line: 1, column: 1),
          ]),
        ),
        equals(JsonArray(<JsonValue>[const JsonNumber.integer(7)])),
      );
      expect(
        jsonValueFromAst(
          ASTNode(ruleName: 'object', children: <Object>[
            ASTNode(ruleName: 'pair', children: <Object>[
              Token(type: 'STRING', value: 'k', line: 1, column: 1),
              Token(type: 'NUMBER', value: '7', line: 1, column: 5),
            ]),
          ]),
        ),
        equals(
            JsonObject(<String, JsonValue>{'k': const JsonNumber.integer(7)})),
      );
      expect(
        () => jsonValueFromToken(
            Token(type: 'STRING', value: '\u0000', line: 1, column: 1)),
        throwsA(isA<JsonValueException>()),
      );
      expect(
        () => jsonValueFromToken(
            Token(type: 'STRING', value: r'\x', line: 1, column: 1)),
        throwsA(isA<JsonValueException>()),
      );
      expect(
        () => jsonValueFromToken(
            Token(type: 'STRING', value: r'\', line: 1, column: 1)),
        throwsA(isA<JsonValueException>()),
      );
      expect(
        () => jsonValueFromToken(
            Token(type: 'STRING', value: r'\u12', line: 1, column: 1)),
        throwsA(isA<JsonValueException>()),
      );
      expect(
        () => jsonValueFromToken(
            Token(type: 'STRING', value: r'\uD800\u0041', line: 1, column: 1)),
        throwsA(isA<JsonValueException>()),
      );
      expect(
        () => jsonValueFromToken(
            Token(type: 'STRING', value: r'\uDC00', line: 1, column: 1)),
        throwsA(isA<JsonValueException>()),
      );
      // Direct token conversion rejects unescaped '"' and raw lone surrogates.
      expect(
        () => jsonValueFromToken(
            Token(type: 'STRING', value: 'a"b', line: 1, column: 1)),
        throwsA(isA<JsonValueException>()),
      );
      for (final rawBad in <String>[
        String.fromCharCode(0xD800),
        '${String.fromCharCode(0xD800)}x',
        String.fromCharCode(0xDC00),
      ]) {
        expect(
          () => jsonValueFromToken(
              Token(type: 'STRING', value: rawBad, line: 1, column: 1)),
          throwsA(
            isA<JsonValueException>().having(
              (e) => e.errorCode,
              'errorCode',
              equals(JsonValueErrorCode.invalidString),
            ),
          ),
        );
      }
      expect(
        jsonValueFromToken(
            Token(type: 'STRING', value: '\u{1F600}', line: 1, column: 1)),
        equals(const JsonString('\u{1F600}')),
      );
      expect(
        () => jsonValueFromToken(Token(
            type: 'NUMBER',
            value: '1' * (maxNumberLength + 1),
            line: 1,
            column: 1)),
        throwsA(isA<JsonValueException>()),
      );
    });
  });

  group('Standing Rule #20 & 5-Class Security Showcase', () {
    test('Class 1 (CWE-400): Rejects oversized source and excessive nodes', () {
      expect(
        () => parseJsonValue('"${'a' * (maxSourceBytes + 1)}"'),
        throwsA(
          isA<JsonValueException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonValueErrorCode.budgetExceeded),
          ),
        ),
      );

      final huge = List<Object?>.filled(maxVisitedNodes + 1, 0);
      expect(
        () => jsonValueFromNative(huge),
        throwsA(
          isA<JsonValueException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonValueErrorCode.budgetExceeded),
          ),
        ),
      );
    });

    test('Class 2 (CWE-674): Rejects unbalanced depth, deep native, and cycles',
        () {
      expect(
        () => parseJsonValue(']'),
        throwsA(
          isA<JsonValueException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonValueErrorCode.invalidSyntax),
          ),
        ),
      );
      expect(
        parseJsonValue(r'{"a":"\\]{}"}') is JsonObject,
        isTrue,
      );

      final cyclicList = <Object?>[];
      cyclicList.add(cyclicList);
      expect(
        () => jsonValueFromNative(cyclicList),
        throwsA(
          isA<JsonValueException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonValueErrorCode.cyclicStructure),
          ),
        ),
      );

      final cyclicMap = <String, Object?>{};
      cyclicMap['self'] = cyclicMap;
      expect(
        () => jsonValueFromNative(cyclicMap),
        throwsA(
          isA<JsonValueException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonValueErrorCode.cyclicStructure),
          ),
        ),
      );

      Object deep = 0;
      for (var i = 0; i < maxNestingDepth + 2; i++) {
        deep = <Object?>[deep];
      }
      expect(
        () => jsonValueFromNative(deep),
        throwsA(
          isA<JsonValueException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonValueErrorCode.nestingTooDeep),
          ),
        ),
      );

      // Programmatic deep JsonArray chain & 10-way depth-14 DAG in jsonValueToNative.
      JsonValue deepVal = JsonNull.instance;
      for (var i = 0; i < maxNestingDepth + 2; i++) {
        deepVal = JsonArray(<JsonValue>[deepVal]);
      }
      expect(
        () => jsonValueToNative(deepVal),
        throwsA(
          isA<JsonValueException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonValueErrorCode.nestingTooDeep),
          ),
        ),
      );

      JsonValue dagVal = JsonArray(<JsonValue>[JsonNull.instance]);
      for (var i = 0; i < 14; i++) {
        dagVal = JsonArray(List<JsonValue>.filled(10, dagVal));
      }
      expect(
        () => jsonValueToNative(dagVal),
        throwsA(
          isA<JsonValueException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonValueErrorCode.budgetExceeded),
          ),
        ),
      );
    });

    test(
        'Class 3 (CWE-116): Rejects non-string keys, bad types, and surrogates',
        () {
      expect(
        () => jsonValueFromNative(<Object?, Object?>{1: 'a'}),
        throwsA(
          isA<JsonValueException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonValueErrorCode.nonStringObjectKey),
          ),
        ),
      );
      expect(
        () => jsonValueFromNative(DateTime.now()),
        throwsA(
          isA<JsonValueException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonValueErrorCode.unsupportedNativeType),
          ),
        ),
      );
      for (final bad in <String>[
        String.fromCharCode(0xD800),
        '${String.fromCharCode(0xD800)}x',
        String.fromCharCode(0xDC00),
      ]) {
        expect(
          () => parseJsonValue('"$bad"'),
          throwsA(
            isA<JsonValueException>().having(
              (e) => e.errorCode,
              'errorCode',
              equals(JsonValueErrorCode.invalidString),
            ),
          ),
        );
      }
      expect(
        parseJsonValue('"\u00E9\u20AC\u{1F600}"'),
        equals(const JsonString('\u00E9\u20AC\u{1F600}')),
      );
    });

    test('Class 4 (CWE-209): All 9 error variants are payload-blind', () {
      const variants = <JsonValueException>[
        JsonValueException.invalidSyntax(),
        JsonValueException.invalidAst(),
        JsonValueException.invalidString(),
        JsonValueException.invalidNumber(),
        JsonValueException.nestingTooDeep(),
        JsonValueException.budgetExceeded(),
        JsonValueException.unsupportedNativeType(),
        JsonValueException.nonStringObjectKey(),
        JsonValueException.cyclicStructure(),
      ];
      expect(variants, hasLength(JsonValueErrorCode.values.length));
      for (final ex in variants) {
        expect(ex.errorId, equals(ex.errorCode.errorId));
        expect(ex.toString(), equals(ex.message));
      }
      expect(redactedPlaceholder, equals('<redacted>'));
      expect(invalidPlaceholder, equals('<invalid>'));
      expect(jsonValuePackageVersion, equals('0.1.0'));

      try {
        parseJsonValue('SECRET_JSON_PAYLOAD');
        fail('Expected JsonValueException');
      } on JsonValueException catch (e) {
        expect(e.toString(), isNot(contains('SECRET_JSON_PAYLOAD')));
      }
    });

    test('Class 5: 200-case deterministic PRNG property test', () {
      final rng = Random(20270102);
      for (var i = 0; i < 200; i++) {
        final obj = <String, Object?>{
          'id': i,
          'flag': rng.nextBool(),
          'ratio': rng.nextDouble(),
          'empty': null,
          'tags': <String>['t$i', 'v${rng.nextInt(100)}'],
        };
        final val = jsonValueFromNative(obj);
        final back = jsonValueToNative(val) as Map<String, Object?>;
        expect(back['id'], equals(i));
        expect(back['tags'], equals(obj['tags']));
      }
    });

    test('10,000-iteration hostile mutation fuzz loop', () {
      final rng = Random(0xd2001337);
      const alphabet = '0123456789abcdefeE+-."\\/:,[]{}truefalsn \t\n\r\u0000';
      for (var i = 0; i < 10000; i++) {
        final len = rng.nextInt(24);
        final buf = StringBuffer();
        for (var j = 0; j < len; j++) {
          buf.write(alphabet[rng.nextInt(alphabet.length)]);
        }
        try {
          final parsed = parseJsonValue(buf.toString());
          expect(
              jsonValueFromNative(jsonValueToNative(parsed)), equals(parsed));
        } on JsonValueException {
          // Expected for malformed random text.
        }
      }
    });
  });
}
