/// Mirrors of the reference `value` tests.
///
/// Skipped (unrepresentable — Rust memory layout has no Dart
/// meaning): `dyn_value_is_8_bytes`.
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

void main() {
  group('value', () {
    test('int zero round trips', () {
      final v = LispyValue.fromInt(0);
      expect(v.asInt(), equals(0));
      expect(v.isInt(), isTrue);
    });

    test('int positive round trips', () {
      for (final n in [1, 42, 1000000, maxImmediateInt]) {
        expect(LispyValue.fromInt(n).asInt(), equals(n), reason: '$n');
      }
    });

    test('int negative round trips', () {
      for (final n in [-1, -42, -1000000, minImmediateInt]) {
        expect(LispyValue.fromInt(n).asInt(), equals(n), reason: '$n');
      }
    });

    test('int above range asserts in checked mode', () {
      // The reference debug-asserts; Dart asserts are enabled under
      // `dart test`, so this throws AssertionError here too.
      expect(
          () => LispyValue.fromInt(maxImmediateInt + 1),
          throwsA(predicate(
              (e) => e is AssertionError && '$e'.contains('out of range'))));
    });

    test('int low bits are clear', () {
      final v = LispyValue.fromInt(7);
      expect(v.tag(), equals(tagInt));
      expect(v.bits & tagBits, equals(0));
    });

    test('nil is distinct from false', () {
      expect(LispyValue.nil == LispyValue.falseValue, isFalse);
      expect(LispyValue.nil.isNil(), isTrue);
      expect(LispyValue.falseValue.isFalse(), isTrue);
    });

    test('true and false are distinct', () {
      expect(LispyValue.trueValue == LispyValue.falseValue, isFalse);
      expect(LispyValue.trueValue.isTrue(), isTrue);
      expect(LispyValue.falseValue.isFalse(), isTrue);
    });

    test('bool constructor round trips', () {
      expect(LispyValue.fromBool(true).asBool(), equals(true));
      expect(LispyValue.fromBool(false).asBool(), equals(false));
      expect(LispyValue.fromInt(0).asBool(), isNull);
    });

    test('symbol round trips id', () {
      final s = LispyValue.symbol(const SymbolId(42));
      expect(s.asSymbol(), equals(const SymbolId(42)));
      expect(s.isSymbol(), isTrue);
      expect(s.isInt(), isFalse);
    });

    test('symbol max id round trips', () {
      final s = LispyValue.symbol(const SymbolId(0xFFFFFFFF - 1));
      expect(s.asSymbol(), equals(const SymbolId(0xFFFFFFFF - 1)));
    });

    test('two symbols with same id are eq', () {
      final a = LispyValue.symbol(const SymbolId(7));
      final b = LispyValue.symbol(const SymbolId(7));
      expect(a, equals(b));
    });

    test('heap round trips slot address', () {
      // The reference round-trips a real pointer; the port
      // round-trips a slot address through the heap store.
      final v = allocCons(LispyValue.fromInt(1), LispyValue.fromInt(2));
      expect(v.isHeap(), isTrue);
      final addr = v.asHeapAddress();
      expect(addr, isNotNull);
      expect(addr! & tagBits, equals(0));
      // Encodes the slot the payload lives in.
      expect(car(v)!.asInt(), equals(1));
    });

    test('unaligned heap address throws', () {
      // Hard assert in both languages (fires in release too).
      expect(
          () => LispyValue.fromHeap(0x123),
          throwsA(predicate((e) =>
              e is StateError &&
              '$e'.contains('heap pointer must be 8-byte aligned'))));
    });

    test('truthiness follows scheme semantics', () {
      expect(LispyValue.trueValue.isTruthy(), isTrue);
      expect(LispyValue.fromInt(0).isTruthy(), isTrue,
          reason: '0 is truthy in Scheme');
      expect(LispyValue.fromInt(-1).isTruthy(), isTrue);
      expect(LispyValue.symbol(const SymbolId(0)).isTruthy(), isTrue);
      expect(LispyValue.falseValue.isTruthy(), isFalse);
      expect(LispyValue.nil.isTruthy(), isFalse);
    });

    test('bits returns full word', () {
      expect(LispyValue.fromInt(7).bits, equals((7 << 3) | tagInt));
      expect(LispyValue.nil.bits, equals(tagNil));
    });

    test('display renders human text', () {
      expect(LispyValue.fromInt(42).toString(), equals('42'));
      expect(LispyValue.fromInt(-7).toString(), equals('-7'));
      expect(LispyValue.nil.toString(), equals('nil'));
      expect(LispyValue.trueValue.toString(), equals('#t'));
      expect(LispyValue.falseValue.toString(), equals('#f'));
      expect(LispyValue.symbol(const SymbolId(3)).toString(), equals("'sym#3"));
    });

    test('display renders heap with address', () {
      final v = allocCons(LispyValue.fromInt(1), LispyValue.fromInt(2));
      final rendered = v.toString();
      expect(rendered.startsWith('<heap@0x'), isTrue, reason: 'got $rendered');
    });
  });
}
