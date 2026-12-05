/// Mirrors of the reference `heap` tests.
///
/// Skipped (unrepresentable — Rust memory layout has no Dart
/// meaning): `cons_cell_is_32_bytes`, `closure_is_8_aligned`,
/// `lang_string_is_32_bytes`, `lang_string_is_8_aligned`. The two
/// raw-pointer field-offset tests are ported structurally
/// (header class id + payload fields) instead.
library;

import 'dart:convert';

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

bool _bytesEqual(List<int> a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

void main() {
  group('heap', () {
    test('cons cell starts with header', () {
      // Structural port: the raw-pointer offset read is
      // unrepresentable; the header class id and payload are not.
      final c =
          ConsCell(car: LispyValue.fromInt(1), cdr: LispyValue.fromInt(2));
      expect(c.header.classOrKind, equals(classCons));
      expect(c.car, equals(LispyValue.fromInt(1)));
      expect(c.cdr, equals(LispyValue.fromInt(2)));
    });

    test('alloc cons returns heap tagged value', () {
      final v = allocCons(LispyValue.fromInt(1), LispyValue.fromInt(2));
      expect(v.isHeap(), isTrue);
      expect(isCons(v), isTrue);
      expect(car(v), equals(LispyValue.fromInt(1)));
      expect(cdr(v), equals(LispyValue.fromInt(2)));
    });

    test('set field unchecked mutates an alloc cons cell', () {
      final v = allocCons(LispyValue.nil, LispyValue.nil);
      setFieldUnchecked(v, 0, LispyValue.fromInt(3));
      setFieldUnchecked(v, 1, LispyValue.fromInt(4));
      expect(car(v), equals(LispyValue.fromInt(3)));
      expect(cdr(v), equals(LispyValue.fromInt(4)));
      expect(
          () => setFieldUnchecked(v, 2, LispyValue.nil),
          throwsA(predicate((e) =>
              e is StateError &&
              '$e'.contains(
                  'set_field_unchecked: index must be 0 (car) or 1 (cdr)'))));
      expect(
          () => setFieldUnchecked(LispyValue.fromInt(1), 0, LispyValue.nil),
          throwsA(predicate((e) =>
              e is StateError &&
              '$e'.contains('set_field_unchecked: pair is not a heap value'))));
      final s = allocString(utf8.encode('not a cons'));
      expect(
          () => setFieldUnchecked(s, 0, LispyValue.nil),
          throwsA(predicate((e) =>
              e is StateError &&
              '$e'.contains('set_field_unchecked: value is not a cons cell'))));
    });

    test('cons chain renders proper list structure', () {
      final three = allocCons(LispyValue.fromInt(3), LispyValue.nil);
      final two = allocCons(LispyValue.fromInt(2), three);
      final list = allocCons(LispyValue.fromInt(1), two);
      expect(car(list), equals(LispyValue.fromInt(1)));
      final afterFirst = cdr(list)!;
      expect(car(afterFirst), equals(LispyValue.fromInt(2)));
      final afterSecond = cdr(afterFirst)!;
      expect(car(afterSecond), equals(LispyValue.fromInt(3)));
      expect(cdr(afterSecond), equals(LispyValue.nil));
    });

    test('car cdr return none for non cons', () {
      expect(car(LispyValue.fromInt(42)), isNull);
      expect(cdr(LispyValue.fromInt(42)), isNull);
      expect(car(LispyValue.nil), isNull);
      expect(car(LispyValue.trueValue), isNull);
      expect(car(LispyValue.symbol(const SymbolId(1))), isNull);
    });

    test('closure records fn and captures', () {
      final c = Closure(
          fnName: const SymbolId(7),
          captures: [LispyValue.fromInt(1), LispyValue.fromInt(2)]);
      expect(c.fnName, equals(const SymbolId(7)));
      expect(c.captureCount, equals(2));
      expect(c.captures[0], equals(LispyValue.fromInt(1)));
    });

    test('alloc closure returns heap tagged value', () {
      final v = allocClosure(const SymbolId(3), [LispyValue.fromInt(99)]);
      expect(v.isHeap(), isTrue);
      expect(isClosure(v), isTrue);
      final clos = asClosure(v)!;
      expect(clos.fnName, equals(const SymbolId(3)));
      expect(clos.captures, equals([LispyValue.fromInt(99)]));
    });

    test('cons and closure have distinct class ids', () {
      expect(classCons == classClosure, isFalse);
    });

    test('is cons and is closure are mutually exclusive', () {
      final consV = allocCons(LispyValue.nil, LispyValue.nil);
      final closV = allocClosure(const SymbolId(0), []);
      expect(isCons(consV), isTrue);
      expect(isClosure(consV), isFalse);
      expect(isCons(closV), isFalse);
      expect(isClosure(closV), isTrue);
    });

    test('lang string class id is distinct', () {
      expect(classString == classCons, isFalse);
      expect(classString == classClosure, isFalse);
    });

    test('alloc string returns heap tagged value', () {
      final v = allocString(utf8.encode('hello'));
      expect(v.isHeap(), isTrue);
      expect(isString(v), isTrue);
      expect(_bytesEqual(stringBytes(v)!, utf8.encode('hello')), isTrue);
    });

    test('alloc empty string round trips', () {
      final v = allocString([]);
      expect(isString(v), isTrue);
      expect(stringBytes(v)!, isEmpty);
    });

    test('alloc string with utf8 multibyte round trips', () {
      final v = allocString(utf8.encode('café'));
      expect(isString(v), isTrue);
      expect(_bytesEqual(stringBytes(v)!, utf8.encode('café')), isTrue);
    });

    test('is string rejects immediates', () {
      expect(isString(LispyValue.fromInt(0)), isFalse);
      expect(isString(LispyValue.nil), isFalse);
      expect(isString(LispyValue.trueValue), isFalse);
      expect(isString(LispyValue.falseValue), isFalse);
      expect(isString(LispyValue.symbol(const SymbolId(1))), isFalse);
    });

    test('is string rejects cons and closure', () {
      final consV = allocCons(LispyValue.nil, LispyValue.nil);
      final closV = allocClosure(const SymbolId(0), []);
      expect(isString(consV), isFalse);
      expect(isString(closV), isFalse);
    });

    test('string bytes returns none for non string', () {
      final consV = allocCons(LispyValue.nil, LispyValue.nil);
      expect(stringBytes(consV), isNull);
    });

    test('string bytes returns none for immediate', () {
      expect(stringBytes(LispyValue.fromInt(42)), isNull);
    });

    test('string class id is in header', () {
      // Structural port of the raw-pointer read.
      final s = LangString(utf8.encode('abc'));
      expect(s.header.classOrKind, equals(classString));
    });

    test('alloc multiple strings are distinct objects', () {
      final a = allocString(utf8.encode('foo'));
      final b = allocString(utf8.encode('foo'));
      expect(a.bits == b.bits, isFalse,
          reason: 'each alloc_string must allocate a new object');
    });
  });
}
