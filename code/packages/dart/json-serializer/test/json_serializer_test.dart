import 'dart:math';

import 'package:coding_adventures_json_serializer/coding_adventures_json_serializer.dart';
import 'package:coding_adventures_json_value/coding_adventures_json_value.dart'
    show parseJsonValue;
import 'package:test/test.dart';

void main() {
  group('SerializerConfig & Public API', () {
    test('Defaults, equality, hashCode, and stringify helpers', () {
      final cfg = SerializerConfig();
      expect(cfg, equals(SerializerConfig.defaults));
      expect(cfg.hashCode, equals(SerializerConfig.defaults.hashCode));
      expect(
        stringify(<String, Object?>{
          'b': 1,
          'a': <Object?>[true, null]
        }),
        equals('{"b":1,"a":[true,null]}'),
      );
      expect(
        stringifyPretty(<String, Object?>{'b': 1, 'a': 2},
            SerializerConfig(sortKeys: true, trailingNewline: true)),
        equals('{\n  "a": 2,\n  "b": 1\n}\n'),
      );
      expect(
        serialize(const JsonString('\u00E9\u20AC\u{1F600}')),
        equals('"\u00E9\u20AC\u{1F600}"'),
      );
      expect(
        serialize(JsonArray(<JsonValue>[
          const JsonNumber.integer(1),
          const JsonNumber.integer(2),
        ])),
        equals('[1,2]'),
      );
    });

    test('Rejects invalid SerializerConfig parameters', () {
      expect(
        () => SerializerConfig(indentSize: -1),
        throwsA(
          isA<JsonSerializerException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonSerializerErrorCode.invalidConfig),
          ),
        ),
      );
      expect(
        () => SerializerConfig(indentSize: maxIndentSize + 1),
        throwsA(isA<JsonSerializerException>()),
      );
      expect(
        () => SerializerConfig(indentChar: 'x'),
        throwsA(isA<JsonSerializerException>()),
      );
    });
  });

  group('Standing Rule #20 & 5-Class Security Showcase', () {
    test('Class 1 (CWE-400): Rejects oversized output and node counts', () {
      final bigStr = JsonString('a' * maxOutputBytes);
      expect(
        () => serialize(bigStr),
        throwsA(
          isA<JsonSerializerException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonSerializerErrorCode.outputTooLarge),
          ),
        ),
      );

      final bigArr = JsonArray(
        List<JsonValue>.filled(maxVisitedNodes + 1, JsonNull.instance),
      );
      expect(
        () => serialize(bigArr),
        throwsA(
          isA<JsonSerializerException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonSerializerErrorCode.outputTooLarge),
          ),
        ),
      );

      final hugeBigInt = JsonNumber.bigInteger(
        BigInt.one << (maxBigIntBitLength + 1),
      );
      expect(
        () => serialize(hugeBigInt),
        throwsA(
          isA<JsonSerializerException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonSerializerErrorCode.outputTooLarge),
          ),
        ),
      );
    });

    test('Class 2 (CWE-674): Rejects nesting deeper than maxNestingDepth', () {
      JsonValue deep = JsonNull.instance;
      for (var i = 0; i < maxNestingDepth + 2; i++) {
        deep = JsonArray(<JsonValue>[deep]);
      }
      expect(
        () => serialize(deep),
        throwsA(
          isA<JsonSerializerException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonSerializerErrorCode.nestingTooDeep),
          ),
        ),
      );
      expect(
        () => serializePretty(deep),
        throwsA(
          isA<JsonSerializerException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JsonSerializerErrorCode.nestingTooDeep),
          ),
        ),
      );
    });

    test('Class 3 (CWE-116): Rejects NaN, Infinity, and lone surrogates', () {
      for (final bad in <double>[
        double.nan,
        double.infinity,
        double.negativeInfinity,
      ]) {
        expect(
          () => serialize(JsonNumber.rawDecimal(bad)),
          throwsA(
            isA<JsonSerializerException>().having(
              (e) => e.errorCode,
              'errorCode',
              equals(JsonSerializerErrorCode.nonFiniteNumber),
            ),
          ),
        );
      }
      for (final bad in <String>[
        String.fromCharCode(0xD800),
        '${String.fromCharCode(0xD800)}x',
        String.fromCharCode(0xDC00),
      ]) {
        expect(
          () => serialize(JsonString(bad)),
          throwsA(
            isA<JsonSerializerException>().having(
              (e) => e.errorCode,
              'errorCode',
              equals(JsonSerializerErrorCode.invalidString),
            ),
          ),
        );
      }
    });

    test('Class 4 (CWE-209): All 5 error variants are payload-blind', () {
      const variants = <JsonSerializerException>[
        JsonSerializerException.invalidConfig(),
        JsonSerializerException.nonFiniteNumber(),
        JsonSerializerException.invalidString(),
        JsonSerializerException.nestingTooDeep(),
        JsonSerializerException.outputTooLarge(),
      ];
      expect(variants, hasLength(JsonSerializerErrorCode.values.length));
      for (final ex in variants) {
        expect(ex.errorId, equals(ex.errorCode.errorId));
        expect(ex.toString(), equals(ex.message));
      }
      expect(redactedPlaceholder, equals('<redacted>'));
      expect(invalidPlaceholder, equals('<invalid>'));
      expect(jsonSerializerPackageVersion, equals('0.1.0'));
    });

    test('Class 5: 200-case PRNG round-trip property & 10,000 fuzz iterations',
        () {
      final rng = Random(20270103);
      for (var i = 0; i < 200; i++) {
        final cfg = SerializerConfig(
          indentSize: rng.nextInt(5),
          indentChar: rng.nextBool() ? ' ' : '\t',
          sortKeys: rng.nextBool(),
          trailingNewline: rng.nextBool(),
        );
        final val = JsonObject(<String, JsonValue>{
          'z': JsonNumber.integer(rng.nextInt(10000) - 5000),
          'a': JsonString('s$i\n\t"\\/'),
          'm': JsonArray(<JsonValue>[
            JsonBool.of(rng.nextBool()),
            JsonNull.instance,
            JsonNumber.decimal(rng.nextDouble() * 100.0),
          ]),
        });
        expect(parseJsonValue(serialize(val)), equals(val));
        final prettyParsed = parseJsonValue(serializePretty(val, cfg));
        if (cfg.sortKeys) {
          final obj = prettyParsed as JsonObject;
          expect(obj.pairs.keys.toList(), equals(<String>['a', 'm', 'z']));
          for (final e in val.pairs.entries) {
            expect(obj.pairs[e.key], equals(e.value));
          }
        } else {
          expect(prettyParsed, equals(val));
        }
      }

      for (var i = 0; i < 10000; i++) {
        final codeUnit = rng.nextInt(0x100);
        final s = String.fromCharCode(codeUnit);
        final out = serialize(JsonString(s));
        expect(parseJsonValue(out), equals(JsonString(s)));
      }
    });
  });
}
