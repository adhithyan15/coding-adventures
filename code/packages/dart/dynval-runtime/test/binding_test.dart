/// Mirrors of the reference `binding` tests.
///
/// Skipped (unrepresentable — Rust memory layout has no Dart
/// meaning): `binding_value_is_8_bytes`.
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

DispatchCx<LispyBinding> _cx() => DispatchCx<LispyBinding>.forTest();

InlineCache<LispyICEntry> _ic() => InlineCache<LispyICEntry>();

void main() {
  const binding = LispyBinding();

  group('binding', () {
    test('type tag for immediates is low 3 bits', () {
      expect(binding.typeTag(LispyValue.fromInt(0)), equals(0));
      expect(binding.typeTag(LispyValue.nil), equals(1));
      expect(binding.typeTag(LispyValue.falseValue), equals(3));
      expect(binding.typeTag(LispyValue.trueValue), equals(5));
      expect(binding.typeTag(LispyValue.symbol(const SymbolId(7))), equals(2));
    });

    test('type tag for heap returns class id', () {
      final cell = allocCons(LispyValue.fromInt(1), LispyValue.fromInt(2));
      expect(binding.typeTag(cell), equals(classCons));
      final clos = allocClosure(const SymbolId(3), []);
      expect(binding.typeTag(clos), equals(classClosure));
    });

    test('class of returns correct kind', () {
      expect(binding.classOf(LispyValue.fromInt(0)), equals(LispyClass.int));
      expect(binding.classOf(LispyValue.nil), equals(LispyClass.nil));
      expect(binding.classOf(LispyValue.trueValue), equals(LispyClass.bool));
      expect(binding.classOf(LispyValue.symbol(const SymbolId(0))),
          equals(LispyClass.symbol));
      final cell = allocCons(LispyValue.fromInt(1), LispyValue.fromInt(2));
      expect(binding.classOf(cell), equals(LispyClass.cons));
      final clos = allocClosure(const SymbolId(0), []);
      expect(binding.classOf(clos), equals(LispyClass.closure));
    });

    test('dyn class to class id is stable', () {
      expect(LispyClass.int.toClassId(), equals(LispyClass.int.toClassId()));
      final ids = {
        for (final c in [
          LispyClass.int,
          LispyClass.nil,
          LispyClass.bool,
          LispyClass.symbol,
          LispyClass.cons,
          LispyClass.closure,
        ])
          c.toClassId()
      };
      expect(ids.length, equals(6));
    });

    test('is truthy follows scheme semantics', () {
      expect(binding.isTruthy(LispyValue.fromInt(0)), isTrue);
      expect(binding.isTruthy(LispyValue.trueValue), isTrue);
      expect(binding.isTruthy(LispyValue.symbol(const SymbolId(1))), isTrue);
      expect(binding.isTruthy(LispyValue.falseValue), isFalse);
      expect(binding.isTruthy(LispyValue.nil), isFalse);
    });

    test('equal compares immediates by bits', () {
      expect(
          binding.equal(LispyValue.fromInt(5), LispyValue.fromInt(5)), isTrue);
      expect(
          binding.equal(LispyValue.fromInt(5), LispyValue.fromInt(6)), isFalse);
      expect(binding.equal(LispyValue.nil, LispyValue.nil), isTrue);
      expect(binding.equal(LispyValue.nil, LispyValue.falseValue), isFalse);
    });

    test('equal is structural for cons cells', () {
      final a = allocCons(LispyValue.fromInt(1), LispyValue.fromInt(2));
      final b = allocCons(LispyValue.fromInt(1), LispyValue.fromInt(2));
      expect(binding.equal(a, b), isTrue,
          reason: '(1 . 2) equal? (1 . 2) — distinct allocations');
      expect(binding.identical(a, b), isFalse,
          reason: 'different allocations are not eq?');
    });

    test('equal recurses through proper lists', () {
      final a = allocCons(LispyValue.fromInt(1),
          allocCons(LispyValue.fromInt(2), LispyValue.nil));
      final b = allocCons(LispyValue.fromInt(1),
          allocCons(LispyValue.fromInt(2), LispyValue.nil));
      expect(binding.equal(a, b), isTrue);
    });

    test('identical is eq question mark semantics', () {
      expect(binding.identical(LispyValue.fromInt(7), LispyValue.fromInt(7)),
          isTrue);
      expect(binding.identical(LispyValue.nil, LispyValue.nil), isTrue);
      final a = allocCons(LispyValue.fromInt(1), LispyValue.nil);
      final b = allocCons(LispyValue.fromInt(1), LispyValue.nil);
      expect(binding.identical(a, b), isFalse,
          reason: 'different allocations differ in eq?');
    });

    test('hash is deterministic', () {
      final a = LispyValue.fromInt(99);
      expect(binding.hash(a), equals(binding.hash(a)));
      expect(
          binding.hash(LispyValue.fromInt(99)) ==
              binding.hash(LispyValue.fromInt(100)),
          isFalse);
    });

    test('trace value skips immediates', () {
      final v = _RecordingVisitor();
      binding.traceValue(LispyValue.fromInt(7), v);
      binding.traceValue(LispyValue.nil, v);
      binding.traceValue(LispyValue.symbol(const SymbolId(1)), v);
      expect(v.seen, isEmpty, reason: 'immediates carry no references');
    });

    test('trace value yields heap pointer', () {
      final cell = allocCons(LispyValue.fromInt(1), LispyValue.fromInt(2));
      final v = _RecordingVisitor();
      binding.traceValue(cell, v);
      expect(v.seen, equals([cell.bits]));
    });

    test('trace object walks cons cell', () {
      final cell = allocCons(LispyValue.fromInt(7), LispyValue.fromInt(8));
      final header = headerOf(cell)!;
      final v = _RecordingVisitor();
      binding.traceObject(header, v);
      expect(v.seen.length, equals(2));
      expect(v.seen[0], equals(LispyValue.fromInt(7).bits));
      expect(v.seen[1], equals(LispyValue.fromInt(8).bits));
    });

    test('trace object walks closure captures', () {
      final captures = [
        LispyValue.fromInt(10),
        LispyValue.fromInt(20),
        LispyValue.trueValue
      ];
      final clos = allocClosure(const SymbolId(1), captures);
      final header = headerOf(clos)!;
      final v = _RecordingVisitor();
      binding.traceObject(header, v);
      expect(v.seen.length, equals(captures.length));
      for (var i = 0; i < v.seen.length; i++) {
        expect(v.seen[i], equals(captures[i].bits));
      }
    });

    test('apply callable rejects non closure', () {
      expect(() => binding.applyCallable(LispyValue.fromInt(0), [], _cx()),
          throwsA(equals(const NotCallable())));
    });

    test('apply callable on closure returns pr2 placeholder error', () {
      final clos = allocClosure(const SymbolId(0), []);
      try {
        binding.applyCallable(clos, [], _cx());
        fail('expected Custom');
      } on Custom catch (e) {
        expect(e.message.contains('PR 4'), isTrue);
      }
    });

    test('send message returns no such method', () {
      try {
        binding.sendMessage(LispyValue.nil, intern('foo'), [], _ic(), _cx());
        fail('expected NoSuchMethod');
      } on NoSuchMethod catch (e) {
        expect(e.selector, equals(intern('foo')));
      }
    });

    test('load store property return no such property', () {
      expect(() => binding.loadProperty(LispyValue.nil, intern('x'), _ic()),
          throwsA(isA<NoSuchProperty>()));
      expect(
          () => binding.storeProperty(
              LispyValue.nil, intern('x'), LispyValue.fromInt(0), _ic()),
          throwsA(isA<NoSuchProperty>()));
    });

    test('resolve builtin finds each tw00 name', () {
      for (final name in [
        '+',
        '-',
        '*',
        '/',
        '=',
        '<',
        '>',
        'cons',
        'car',
        'cdr',
        'null?',
        'pair?',
        'number?',
        'symbol?',
        'print'
      ]) {
        expect(binding.resolveBuiltin(name), isNotNull,
            reason: '$name should resolve');
      }
    });

    test('resolve builtin returns none for unknown', () {
      expect(binding.resolveBuiltin('does_not_exist'), isNull);
    });

    test('resolved builtin executes', () {
      final plus = binding.resolveBuiltin('+')!;
      expect(plus([LispyValue.fromInt(2), LispyValue.fromInt(3)]),
          equals(LispyValue.fromInt(5)));
    });

    test('box then materialize round trips', () {
      for (final v in [
        LispyValue.fromInt(42),
        LispyValue.fromInt(-1),
        LispyValue.nil,
        LispyValue.trueValue,
        LispyValue.falseValue,
        LispyValue.symbol(const SymbolId(7)),
      ]) {
        final (repr, raw) = binding.boxValue(v);
        expect(repr, equals(const BoxedRef()));
        expect(binding.materializeValue(repr, raw), equals(v));
      }
    });

    test('materialize unboxed i64', () {
      expect(binding.materializeValue(const I64Unboxed(), 99),
          equals(LispyValue.fromInt(99)));
    });

    test('materialize unboxed bool', () {
      expect(binding.materializeValue(const BoolUnboxed(), 1),
          equals(LispyValue.trueValue));
      expect(binding.materializeValue(const BoolUnboxed(), 0),
          equals(LispyValue.falseValue));
    });

    test('invalidate ics default is no op', () {
      final inv = _CountingInvalidator();
      binding.invalidateIcs(inv);
      expect(inv.calls, equals(0),
          reason: 'Lispy has no class redefinition; should not invalidate');
    });

    test('language name is lispy', () {
      expect(binding.languageName, equals('lispy'));
    });
  });
}

class _RecordingVisitor implements ValueVisitor {
  final seen = <int>[];

  @override
  void visitValue(int raw) {
    seen.add(raw);
  }
}

class _CountingInvalidator implements ICInvalidator {
  int calls = 0;

  @override
  void invalidateIc(ICId ic) {
    calls++;
  }

  @override
  void invalidateClass(ClassId cls) {
    calls++;
  }
}
