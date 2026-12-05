/// Edge tests: uncovered arms, fail-closed pins, and corners.
library;

import 'dart:convert';

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

LispyValue i(int n) => LispyValue.fromInt(n);

void main() {
  group('value edges', () {
    test('display renders unknown tag', () {
      expect(
          LispyValue.fromRawBits(4).toString(), equals('<unknown-tag@0b100>'));
      expect(
          LispyValue.fromRawBits(6).toString(), equals('<unknown-tag@0b110>'));
    });

    test('accessor none arms', () {
      expect(LispyValue.nil.asInt(), isNull);
      expect(LispyValue.trueValue.asInt(), isNull);
      expect(i(1).asSymbol(), isNull);
      expect(i(1).asHeapAddress(), isNull);
      expect(LispyValue.nil.asHeapAddress(), isNull);
      expect(LispyValue.trueValue.asBool(), equals(true));
    });

    test('equality and hash codes', () {
      expect(i(1) == i(1), isTrue);
      expect(i(1) == i(2), isFalse);
      expect(i(1) == 'x', isFalse);
      expect(i(1).hashCode, equals(i(1).hashCode));
    });

    test('heap truthiness', () {
      final v = allocCons(i(1), i(2));
      expect(v.isTruthy(), isTrue);
    });
  });

  group('intern edges', () {
    test('unknown ids yield null', () {
      expect(nameOf(const SymbolId(99999)), isNull);
      expect(nameOf(const SymbolId(-1)), isNull);
    });
  });

  group('heap edges', () {
    test('asClosure none arm', () {
      expect(asClosure(i(1)), isNull);
      expect(asClosure(allocCons(i(1), i(2))), isNull);
    });

    test('fabricated heap bits fail closed', () {
      // Impossible addresses throw StateError instead of
      // dereferencing garbage (undefined behavior upstream).
      final bad = LispyValue.fromRawBits((999999 << 3) | 7);
      expect(bad.isHeap(), isTrue);
      expect(() => car(bad), throwsA(isA<StateError>()));
      expect(() => cdr(bad), throwsA(isA<StateError>()));
      expect(() => typeTagOf(bad), throwsA(isA<StateError>()));
      expect(() => stringBytes(bad), throwsA(isA<StateError>()));
      expect(() => setFieldUnchecked(bad, 0, i(1)), throwsA(isA<StateError>()));
    });

    test('builtin closure query', () {
      final v = allocBuiltinClosure(const SymbolId(11));
      expect(isClosure(v), isTrue);
      final clos = asClosure(v)!;
      expect(clos.fnName, equals(const SymbolId(11)));
      expect(clos.isBuiltin(), isTrue);
      expect(clos.captureCount, equals(0));
      final user = allocClosure(const SymbolId(1), [i(1)]);
      expect(asClosure(user)!.isBuiltin(), isFalse);
    });

    test('heap displays', () {
      final cell = ConsCell(car: i(1), cdr: i(2));
      expect(cell.toString(), contains('ConsCell'));
      expect(cell.toString(), contains('car: 1'));
      final clos = Closure(fnName: const SymbolId(3), captures: [i(9)]);
      expect(clos.toString(), contains('Closure'));
      final s = LangString(utf8.encode('hi'));
      expect(s.toString(), contains('hi'));
      final raw = LangString([0xFF, 0xFE]);
      expect(raw.toString(), contains('raw bytes'));
    });

    test('string display keeps a leading BOM', () {
      // Dart's utf8.decode strips it; from_utf8 keeps it.
      final bom = LangString([0xEF, 0xBB, 0xBF, 0x41]);
      expect(bom.toString(), equals('LangString("\u{FEFF}A")'));
    });
  });

  group('abi edges', () {
    test('dyn pair rest refuses non pairs', () {
      expect(
          () => dynPairRest(i(5).bits),
          throwsA(predicate((e) =>
              e is StateError &&
              '$e'.contains(
                  'dyn_pair_rest: argument with tag 0 (int) is not a pair'))));
    });

    test('dyn apply closure errors exactly', () {
      // Non-closure: names the tag, never the word.
      expect(
          () => dynApplyClosure(i(-5).bits, []),
          throwsA(predicate((e) =>
              e is StateError &&
              e.message ==
                  'dyn_apply_closure: argument 0xffffffffffffffd8 '
                      'is not a closure')));
      // Real closure: PR-2 placeholder.
      final clos = allocClosure(const SymbolId(1), []);
      expect(
          () => dynApplyClosure(clos.bits, []),
          throwsA(predicate((e) =>
              e is StateError &&
              e.message ==
                  'dyn_apply_closure: closure dispatch is not wired in '
                      'PR 2; lands in PR 4 (vm-core wiring)')));
    });

    test('dyn closure capture count refuses non closure', () {
      expect(
          () => dynClosureCaptureCount(i(1).bits),
          throwsA(predicate((e) =>
              e is StateError &&
              e.message == 'dyn_closure_capture_count: not a closure')));
    });
  });

  group('binding edges', () {
    const binding = LispyBinding();

    test('class of string and reserved tags', () {
      final s = allocString(utf8.encode('x'));
      expect(binding.classOf(s), equals(LispyClass.string));
      expect(binding.classOf(LispyValue.fromRawBits(4)), isNull);
      expect(binding.classOf(LispyValue.fromRawBits(6)), isNull);
    });

    test('equal mixed shapes', () {
      final c = allocCons(i(1), i(2));
      expect(binding.equal(c, i(1)), isFalse);
      expect(binding.equal(i(1), c), isFalse);
      final a = allocString(utf8.encode('ab'));
      final b = allocString(utf8.encode('ab'));
      final d = allocString(utf8.encode('xy'));
      final e = allocString(utf8.encode('abc'));
      expect(binding.equal(a, b), isTrue);
      expect(binding.equal(a, d), isFalse);
      expect(binding.equal(a, e), isFalse);
      expect(binding.equal(a, i(1)), isFalse);
    });

    test('trace object skips strings and unknown classes', () {
      final s = allocString(utf8.encode('x'));
      final v = _RecordingVisitor();
      binding.traceObject(headerOf(s)!, v);
      expect(v.seen, isEmpty);
      final foreign = ObjectHeader(classOrKind: 99, sizeBytes: 16);
      binding.traceObject(foreign, v);
      expect(v.seen, isEmpty);
      // A standalone (never allocated) cons header is skipped, not
      // crashed on.
      final standalone = ConsCell(car: i(1), cdr: i(2)).header;
      binding.traceObject(standalone, v);
      expect(v.seen, isEmpty);
    });

    test('type tag on fabricated heap fails closed', () {
      final bad = LispyValue.fromRawBits((888888 << 3) | 7);
      expect(() => binding.typeTag(bad), throwsA(isA<StateError>()));
    });

    test('resolve builtin finds every name', () {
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
        'print',
        '_move',
        'dyn_nil',
        'dyn_symbol',
        'make_closure',
        'make_builtin_closure',
        'string?',
        'string-length',
        'string-ref',
        'substring',
        'string-append',
        'make-string',
        'string=?',
        'string<?',
        'string>?',
        'number->string',
        'string->number',
        'string->symbol',
        'symbol->string',
        'char-alphabetic?',
        'char-numeric?',
        'char-whitespace?',
        'char-upper-case?',
        'char-lower-case?',
        'char->integer',
        'integer->char',
        'char-upcase',
        'char-downcase',
        '<=',
        '>=',
        'quotient',
        'remainder',
        'modulo',
        'not',
        'boolean?',
        'equal?',
        'list',
        'list?',
        'length',
        'append',
        'reverse',
        'list-ref',
        'assoc',
        'symbol-append',
      ]) {
        expect(binding.resolveBuiltin(name), isNotNull, reason: name);
      }
    });

    test('materialize float and derived arms', () {
      // 0x400C000000000000 is exactly 3.5 → int 3.
      expect(binding.materializeValue(const F64Unboxed(), 0x400C000000000000),
          equals(i(3)));
      // NaN → 0 (no assert: 0 is in range).
      expect(binding.materializeValue(const F64Unboxed(), 0x7FF8000000000000),
          equals(i(0)));
      // infinities saturate, then trip the debug range assert —
      // exactly like the reference's debug-only panic.
      expect(
          () =>
              binding.materializeValue(const F64Unboxed(), 0x7FF0000000000000),
          throwsA(isA<AssertionError>()));
      expect(
          () =>
              binding.materializeValue(const F64Unboxed(), 0xFFF0000000000000),
          throwsA(isA<AssertionError>()));
      // DerivedPtr: low 3 bits cleared, heap tag set.
      final v = binding.materializeValue(
          const DerivedPtr(baseRegister: 0, offset: 0), 0x1B);
      expect(v.isHeap(), isTrue);
      expect(v.asHeapAddress(), equals(0x18));
    });

    test('string class id maps', () {
      expect(LispyClass.string.toClassId(), equals(const ClassId(3)));
    });

    test('ic entry equality', () {
      const a = LispyICEntry(tag: 1, target: 2);
      expect(a == const LispyICEntry(tag: 1, target: 2), isTrue);
      expect(a == const LispyICEntry(tag: 9, target: 2), isFalse);
      expect(a == const LispyICEntry(tag: 1, target: 9), isFalse);
      expect(a.hashCode, equals(a.hashCode));
    });

    test('binding equality and display', () {
      expect(const LispyBinding() == const LispyBinding(), isTrue);
      expect(const LispyBinding() == 'x', isFalse);
      expect(
          const LispyBinding().hashCode, equals(const LispyBinding().hashCode));
      expect(const LispyBinding().toString(), equals('LispyBinding'));
    });
  });

  group('builtins edges', () {
    test('wrong arity throws everywhere', () {
      void throwsZero(String name, LispyValue Function(List<LispyValue>) f,
          [int bad = 0]) {
        final args = List.filled(bad, i(1));
        expect(() => f(args), throwsA(isA<TypeError>()), reason: name);
      }

      throwsZero('cons', cons, 1);
      throwsZero('car', builtins.car, 0);
      throwsZero('cdr', builtins.cdr, 2);
      throwsZero('null?', nullP, 0);
      throwsZero('pair?', pairP, 2);
      throwsZero('number?', numberP, 0);
      throwsZero('symbol?', symbolP, 3);
      throwsZero('boolean?', booleanP, 0);
      throwsZero('div', div, 0);
      throwsZero('dynSymbol', builtins.dynSymbol, 0);
      throwsZero('makeClosure', makeClosure, 0);
      throwsZero('makeBuiltinClosure', makeBuiltinClosure, 0);
      throwsZero('makeBuiltinClosure2', makeBuiltinClosure, 2);
      throwsZero('string?', stringP, 0);
      throwsZero('stringLength', stringLength, 2);
      throwsZero('stringRef', stringRef, 1);
      throwsZero('substring', substring, 2);
      throwsZero('stringAppend', stringAppend, 1);
      throwsZero('makeString', makeString, 3);
      throwsZero('makeStringWithin', (a) => makeStringWithin(a, 9), 1);
      throwsZero('stringEqP', stringEqP, 1);
      throwsZero('stringLtP', stringLtP, 3);
      throwsZero('stringGtP', stringGtP, 0);
      throwsZero('numberToString', numberToString, 2);
      throwsZero('stringToNumber', stringToNumber, 0);
      throwsZero('stringToSymbol', stringToSymbol, 2);
      throwsZero('symbolToString', symbolToString, 0);
      for (final entry in [
        charAlphabeticP,
        charNumericP,
        charWhitespaceP,
        charUpperCaseP,
        charLowerCaseP,
        charToInteger,
        integerToChar,
        charUpcase,
        charDowncase,
      ]) {
        throwsZero('char', entry, 0);
      }
      throwsZero('quotient', quotient, 1);
      throwsZero('remainder', remainder, 3);
      throwsZero('modulo', modulo, 0);
      throwsZero('equalP', equalP, 1);
      throwsZero('listP', listP, 0);
      throwsZero('length', length, 2);
      throwsZero('append', append, 1);
      throwsZero('reverse', reverse, 0);
      throwsZero('listRef', listRef, 3);
      throwsZero('assoc', assoc, 1);
    });

    test('make closure paths', () {
      final v = makeClosure([LispyValue.symbol(intern('mk')), i(1)]);
      expect(isClosure(v), isTrue);
      expect(asClosure(v)!.captureCount, equals(1));
      final b = makeBuiltinClosure([LispyValue.symbol(intern('bi'))]);
      expect(asClosure(b)!.isBuiltin(), isTrue);
    });

    test('dyn symbol builtin checks type', () {
      expect(builtins.dynSymbol([LispyValue.symbol(intern('ds'))]),
          equals(LispyValue.symbol(intern('ds'))));
      expect(() => builtins.dynSymbol([i(1)]), throwsA(isA<TypeError>()));
    });

    test('extreme arithmetic at the int floor', () {
      // Negating the floor overflows the ±2^60 box (via the box
      // check — asInt can never yield i64::MIN, so there is no
      // MIN arm; see the lib comments).
      expect(
          () => sub([i(minImmediateInt)]),
          throwsA(predicate(
              (e) => e is TypeError && e.message.contains('overflow'))));
      expect(
          () => quotient([i(minImmediateInt), i(-1)]),
          throwsA(predicate(
              (e) => e is TypeError && e.message.contains('overflow'))));
      // Remainder/modulo of floor/-1 are exact zeros (no throw).
      expect(remainder([i(minImmediateInt), i(-1)]), equals(i(0)));
      expect(modulo([i(minImmediateInt), i(-1)]), equals(i(0)));
    });

    test('string conversion edges', () {
      // Valid i64 outside ±2^60 boxes to a TypeError, not #f.
      expect(
          () => stringToNumber([s('2000000000000000000')]),
          throwsA(predicate(
              (e) => e is TypeError && e.message.contains('overflow'))));
      // Beyond i64 the parse itself fails, like the reference: #f.
      expect(stringToNumber([s('99999999999999999999999')]),
          equals(LispyValue.falseValue));
      // Invalid UTF-8 decodes to nothing.
      final raw = allocString([0xFF, 0xFE]);
      expect(stringToNumber([raw]), equals(LispyValue.falseValue));
      expect(
          () => stringToSymbol([raw]),
          throwsA(predicate(
              (e) => e is TypeError && e.message.contains('not valid UTF-8'))));
      expect(stringLength([raw]), equals(i(2)));
      expect(() => symbolToString([i(1)]), throwsA(isA<TypeError>()));
      expect(
          () => symbolToString([LispyValue.symbol(const SymbolId(77777))]),
          throwsA(predicate(
              (e) => e is TypeError && '$e'.contains('SymbolId(77777)'))));
      expect(
          () => symbolAppend([
                LispyValue.symbol(const SymbolId(77777)),
                LispyValue.symbol(intern('ok'))
              ]),
          throwsA(isA<TypeError>()));
      expect(
          () => symbolAppend([
                LispyValue.symbol(intern('ok')),
                LispyValue.symbol(const SymbolId(77777))
              ]),
          throwsA(isA<TypeError>()));
    });

    test('string comparison shapes', () {
      // Prefix relations exercise the length arm.
      expect(stringLtP([s('abc'), s('abcd')]), equals(LispyValue.trueValue));
      expect(stringGtP([s('abcd'), s('abc')]), equals(LispyValue.trueValue));
      expect(stringEqP([s('abc'), s('abcd')]), equals(LispyValue.falseValue));
    });

    test('char conversion rejects bad code points', () {
      expect(() => charToInteger([i(-1)]), throwsA(isA<TypeError>()));
      expect(() => charToInteger([i(0x110000)]), throwsA(isA<TypeError>()));
      expect(() => integerToChar([i(-1)]), throwsA(isA<TypeError>()));
    });

    test('improper list operations refuse', () {
      expect(() => append([i(1), LispyValue.nil]), throwsA(isA<TypeError>()));
      expect(() => reverse([i(1)]), throwsA(isA<TypeError>()));
      // Non-pair element inside the alist is skipped.
      final alist = list([i(1)]);
      expect(assoc([i(1), alist]), equals(LispyValue.falseValue));
    });

    test('checked ops report true i64 overflow both directions', () {
      // True i64 overflow needs multi-arg accumulation past ±2^63;
      // single-pair extremes only reach the ±2^60 box check.
      void overflows(String op, LispyValue Function(List<LispyValue>) f,
          List<LispyValue> args) {
        expect(
            () => f(args),
            throwsA(predicate(
                (e) => e is TypeError && e.message == '$op: integer overflow')),
            reason: op);
      }

      final lo = i(minImmediateInt);
      final hi = i(maxImmediateInt);
      overflows('+', add, List.filled(10, hi));
      overflows('+', add, List.filled(10, lo));
      overflows('-', sub, [hi, ...List.filled(10, lo)]);
      overflows('-', sub, [lo, ...List.filled(10, hi)]);
      overflows('*', mul, [hi, hi]);
      overflows('*', mul, [lo, hi]);
    });

    test('valuesEqual returns false past the 4096-pair cap', () {
      LispyValue chain(int depth) {
        var tail = LispyValue.nil;
        for (var d = 0; d < depth; d++) {
          tail = allocCons(i(d), tail);
        }
        return tail;
      }

      // Shallow lists compare structurally.
      expect(valuesEqual(chain(3), chain(3)), isTrue);
      // Past the cap the reference answers false (safe-conservative);
      // the spine dive leaves one deferred car pair per level.
      expect(valuesEqual(chain(5000), chain(5000)), isFalse);
    });

    test('string->number trims every Rust whitespace class', () {
      final classes = <String>[
        '\t', '\n', '\v', '\f', '\r', // 0x09-0x0D
        ' ', '\u{85}', '\u{A0}', '\u{1680}', // 0x20, 0x85, 0xA0, 0x1680
        for (var c = 0x2000; c <= 0x200A; c++) String.fromCharCode(c),
        '\u{2028}', '\u{2029}', '\u{202F}', '\u{205F}',
        '\u{3000}', // 0x2028/29/2F/5F/3000
      ];
      for (final w in classes) {
        final tag = 'U+${w.codeUnitAt(0).toRadixString(16)}';
        expect(stringToNumber([s('$w' '42$w')]), equals(i(42)), reason: tag);
      }
      // FEFF and U+180E are not Rust whitespace: no trim, no parse.
      expect(stringToNumber([s('\u{FEFF}42')]), equals(LispyValue.falseValue));
      expect(stringToNumber([s('\u{180E}42')]), equals(LispyValue.falseValue));
    });

    test('string builtins keep a leading BOM', () {
      // Dart's utf8.decode strips it; from_utf8 keeps it, so the
      // reference counts, indexes, and parses the BOM as a char.
      final bom42 = allocString([0xEF, 0xBB, 0xBF, 0x34, 0x32]);
      expect(stringLength([bom42]), equals(i(3)));
      expect(stringRef([bom42, i(0)]), equals(i(0xFEFF)));
      expect(stringRef([bom42, i(1)]), equals(i(0x34)));
      expect(stringToNumber([bom42]), equals(LispyValue.falseValue));
      final sym = stringToSymbol([bom42]);
      expect(stringBytes(symbolToString([sym]))!,
          equals([0xEF, 0xBB, 0xBF, 0x34, 0x32]));
      expect(
          stringBytes(substring([bom42, i(1), i(3)]))!, equals([0x34, 0x32]));
    });
  });
}

LispyValue s(String text) => allocString(utf8.encode(text));

int typeTagOf(LispyValue v) => const LispyBinding().typeTag(v);

class _RecordingVisitor implements ValueVisitor {
  final seen = <int>[];

  @override
  void visitValue(int raw) {
    seen.add(raw);
  }
}
