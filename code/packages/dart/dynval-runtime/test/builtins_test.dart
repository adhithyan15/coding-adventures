/// Mirrors of the reference `builtins` tests.
///
/// Builtins `car`/`cdr`/`dynSymbol` collide with heap/abi names at
/// the barrel (like the reference's module paths), so this file
/// imports the builtins library with a prefix for those three.
library;

import 'dart:convert';

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

LispyValue i(int n) => LispyValue.fromInt(n);

LispyValue s(String text) => allocString(utf8.encode(text));

Trap _bounds() => const Trap(kind: 'Trap.Bounds');
Trap _overflow() => const Trap(kind: 'Trap.Overflow');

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
  group('builtins', () {
    test('add zero args is zero', () {
      expect(add([]), equals(i(0)));
    });

    test('add two args sums', () {
      expect(add([i(1), i(2)]), equals(i(3)));
    });

    test('add many args sums', () {
      expect(add([i(1), i(2), i(3), i(4)]), equals(i(10)));
    });

    test('add negative args', () {
      expect(add([i(-1), i(-2)]), equals(i(-3)));
    });

    test('add rejects non int', () {
      expect(
          () => add([i(1), LispyValue.trueValue]), throwsA(isA<TypeError>()));
    });

    test('sub zero args errors', () {
      expect(() => sub([]), throwsA(isA<TypeError>()));
    });

    test('sub one arg negates', () {
      expect(sub([i(7)]), equals(i(-7)));
      expect(sub([i(-7)]), equals(i(7)));
    });

    test('sub many args left to right', () {
      expect(sub([i(10), i(2), i(3)]), equals(i(5)));
    });

    test('mul zero args is one', () {
      expect(mul([]), equals(i(1)));
    });

    test('mul args multiply', () {
      expect(mul([i(2), i(3), i(4)]), equals(i(24)));
    });

    test('div one arg inverts', () {
      expect(div([i(7)]), equals(i(0)));
      expect(div([i(1)]), equals(i(1)));
    });

    test('div many args left to right', () {
      expect(div([i(100), i(2), i(5)]), equals(i(10)));
    });

    test('div by zero errors', () {
      expect(
          () => div([i(7), i(0)]),
          throwsA(
              predicate((e) => e is TypeError && e.message.contains('zero'))));
    });

    test('div int min div neg one returns overflow error', () {
      try {
        div([i(minImmediateInt), i(-1)]);
        fail('expected overflow');
      } on TypeError catch (e) {
        expect(e.message.contains('overflow'), isTrue,
            reason: 'expected overflow error, got $e');
      }
    });

    test('add overflow returns error', () {
      expect(
          () => add([i(maxImmediateInt), i(1)]),
          throwsA(predicate(
              (e) => e is TypeError && e.message.contains('overflow'))));
    });

    test('mul overflow returns error', () {
      expect(
          () => mul([i(maxImmediateInt), i(2)]),
          throwsA(predicate(
              (e) => e is TypeError && e.message.contains('overflow'))));
    });

    test('sub overflow returns error', () {
      expect(
          () => sub([i(minImmediateInt), i(1)]),
          throwsA(predicate(
              (e) => e is TypeError && e.message.contains('overflow'))));
    });

    test('div one arg zero errors', () {
      expect(
          () => div([i(0)]),
          throwsA(
              predicate((e) => e is TypeError && e.message.contains('zero'))));
    });

    test('eq returns bool', () {
      expect(eq([i(7), i(7)]), equals(LispyValue.trueValue));
      expect(eq([i(7), i(8)]), equals(LispyValue.falseValue));
    });

    test('lt returns bool', () {
      expect(lt([i(1), i(2)]), equals(LispyValue.trueValue));
      expect(lt([i(2), i(1)]), equals(LispyValue.falseValue));
      expect(lt([i(1), i(1)]), equals(LispyValue.falseValue));
    });

    test('gt returns bool', () {
      expect(gt([i(2), i(1)]), equals(LispyValue.trueValue));
      expect(gt([i(1), i(2)]), equals(LispyValue.falseValue));
    });

    test('comparisons reject wrong arity', () {
      expect(() => eq([i(1)]), throwsA(isA<RuntimeError>()));
      expect(() => lt([i(1), i(2), i(3)]), throwsA(isA<RuntimeError>()));
    });

    test('cons then car cdr round trips', () {
      final pair = cons([i(7), i(8)]);
      expect(builtins.car([pair]), equals(i(7)));
      expect(builtins.cdr([pair]), equals(i(8)));
    });

    test('car of non pair errors', () {
      expect(() => builtins.car([i(7)]), throwsA(isA<RuntimeError>()));
      expect(
          () => builtins.car([LispyValue.nil]), throwsA(isA<RuntimeError>()));
    });

    test('cdr of non pair errors', () {
      expect(() => builtins.cdr([i(7)]), throwsA(isA<RuntimeError>()));
    });

    test('null p only true for nil', () {
      expect(nullP([LispyValue.nil]), equals(LispyValue.trueValue));
      expect(nullP([LispyValue.falseValue]), equals(LispyValue.falseValue));
      expect(nullP([i(0)]), equals(LispyValue.falseValue));
    });

    test('pair p true for cons', () {
      final p = cons([i(1), i(2)]);
      expect(pairP([p]), equals(LispyValue.trueValue));
      expect(pairP([LispyValue.nil]), equals(LispyValue.falseValue));
      expect(pairP([i(0)]), equals(LispyValue.falseValue));
    });

    test('number p true for int', () {
      expect(numberP([i(0)]), equals(LispyValue.trueValue));
      expect(numberP([i(-1)]), equals(LispyValue.trueValue));
      expect(numberP([LispyValue.trueValue]), equals(LispyValue.falseValue));
    });

    test('symbol p true for interned', () {
      final sym = LispyValue.symbol(intern('foo'));
      expect(symbolP([sym]), equals(LispyValue.trueValue));
      expect(symbolP([i(0)]), equals(LispyValue.falseValue));
      expect(symbolP([LispyValue.nil]), equals(LispyValue.falseValue));
    });

    test('print returns nil', () {
      expect(print([i(7)]), equals(LispyValue.nil));
      expect(() => print([]), throwsA(isA<RuntimeError>()));
      expect(() => print([i(1), i(2)]), throwsA(isA<RuntimeError>()));
    });

    test('move is identity', () {
      expect(move_([i(7)]), equals(i(7)));
      expect(move_([LispyValue.trueValue]), equals(LispyValue.trueValue));
      expect(move_([LispyValue.falseValue]), equals(LispyValue.falseValue));
      expect(move_([LispyValue.nil]), equals(LispyValue.nil));
    });

    test('move rejects wrong arity', () {
      expect(() => move_([]), throwsA(isA<RuntimeError>()));
      expect(() => move_([i(1), i(2)]), throwsA(isA<RuntimeError>()));
    });

    test('dyn nil returns nil', () {
      expect(dynNil([]), equals(LispyValue.nil));
    });

    test('dyn nil rejects args', () {
      expect(() => dynNil([i(1)]), throwsA(isA<RuntimeError>()));
    });

    test('string p true for heap string', () {
      expect(stringP([s('hello')]), equals(LispyValue.trueValue));
    });

    test('string p false for non string', () {
      expect(stringP([i(0)]), equals(LispyValue.falseValue));
      expect(stringP([LispyValue.nil]), equals(LispyValue.falseValue));
      expect(stringP([LispyValue.symbol(intern('x'))]),
          equals(LispyValue.falseValue));
    });

    test('string length ascii', () {
      expect(stringLength([s('hello')]), equals(i(5)));
      expect(stringLength([s('')]), equals(i(0)));
      expect(stringLength([s('a')]), equals(i(1)));
    });

    test('string length multibyte', () {
      expect(stringLength([s('café')]), equals(i(4)));
    });

    test('string ref returns codepoint', () {
      expect(stringRef([s('hello'), i(0)]), equals(i(104)));
      expect(stringRef([s('hello'), i(1)]), equals(i(101)));
    });

    test('string ref last char', () {
      expect(stringRef([s('hello'), i(4)]), equals(i(111)));
    });

    test('string ref out of bounds errors', () {
      expect(() => stringRef([s('hi'), i(2)]), throwsA(isA<RuntimeError>()));
      expect(() => stringRef([s('hi'), i(-1)]), throwsA(isA<RuntimeError>()));
    });

    test('string ref out of range is trap bounds', () {
      final big = maxImmediateInt;
      for (final idx in [-1, 2, 3, big, minImmediateInt, (1 << 32) + 1]) {
        expect(() => stringRef([s('hi'), i(idx)]), throwsA(equals(_bounds())),
            reason: '"hi"[$idx]');
      }
      expect(() => stringRef([s('é'), i(1)]), throwsA(equals(_bounds())));
      expect(stringRef([s('é'), i(0)]), equals(i(0xE9)));
      final raw = allocString([0xFF, 0xFE]);
      expect(stringRef([raw, i(1)]), equals(i(0xFE)));
      expect(() => stringRef([raw, i(2)]), throwsA(equals(_bounds())));
      expect(() => stringRef([raw, i(-1)]), throwsA(equals(_bounds())));
      expect(() => stringRef([s('hi'), s('0')]), throwsA(isA<TypeError>()));
    });

    test('substring out of range is trap bounds', () {
      final big = maxImmediateInt;
      for (final (a, b) in [
        (-1, 1),
        (3, 1),
        (0, 6),
        (6, 6),
        (0, big),
        (big, big),
        (-1, -1),
        (minImmediateInt, 0)
      ]) {
        expect(() => substring([s('hello'), i(a), i(b)]),
            throwsA(equals(_bounds())),
            reason: 'hello[$a..$b)');
      }
      for (final (a, b, want) in [
        (0, 0, <int>[]),
        (5, 5, <int>[]),
        (0, 5, utf8.encode('hello')),
        (4, 5, utf8.encode('o'))
      ]) {
        final v = substring([s('hello'), i(a), i(b)]);
        expect(_bytesEqual(stringBytes(v)!, want), isTrue,
            reason: 'hello[$a..$b)');
      }
      final raw = allocString([0xFF, 0xFE, 0xFD]);
      expect(() => substring([raw, i(1), i(4)]), throwsA(equals(_bounds())));
      final v = substring([raw, i(1), i(3)]);
      expect(_bytesEqual(stringBytes(v)!, [0xFE, 0xFD]), isTrue);
      expect(() => substring([s('hello'), i(0), s('1')]),
          throwsA(isA<TypeError>()));
    });

    test('string append past the ceiling is trap overflow', () {
      final ab = s('ab');
      final cde = s('cde');
      for (final ceiling in [0, 1, 2, 3, 4]) {
        expect(() => stringAppendWithin([ab, cde], ceiling),
            throwsA(equals(_overflow())),
            reason: 'ceiling $ceiling');
      }
      for (final ceiling in [5, 6, 9223372036854775807]) {
        final v = stringAppendWithin([ab, cde], ceiling);
        expect(_bytesEqual(stringBytes(v)!, utf8.encode('abcde')), isTrue,
            reason: 'ceiling $ceiling');
      }
      expect(() => stringAppendWithin([s(''), cde], 2),
          throwsA(equals(_overflow())));
      expect(() => stringAppendWithin([cde, s('')], 2),
          throwsA(equals(_overflow())));
      expect(stringAppendWithin([s(''), s('')], 0), isNotNull);
      expect(strMaxBytes, equals((1 << 30) - 64));
      expect(stringAppend([ab, cde]), isNotNull);
      expect(() => stringAppendWithin([ab], 9), throwsA(isA<TypeError>()));
      expect(
          () => stringAppendWithin([ab, i(1)], 9), throwsA(isA<TypeError>()));
    });

    test('substring basic', () {
      expect(
          _bytesEqual(stringBytes(substring([s('hello'), i(1), i(4)]))!,
              utf8.encode('ell')),
          isTrue);
    });

    test('substring empty range', () {
      final v = substring([s('hello'), i(2), i(2)]);
      expect(_bytesEqual(stringBytes(v)!, []), isTrue);
    });

    test('substring invalid range errors', () {
      expect(() => substring([s('hello'), i(3), i(1)]),
          throwsA(isA<RuntimeError>()));
      expect(() => substring([s('hello'), i(0), i(10)]),
          throwsA(isA<RuntimeError>()));
    });

    test('string append concatenates', () {
      final v = stringAppend([s('foo'), s('bar')]);
      expect(_bytesEqual(stringBytes(v)!, utf8.encode('foobar')), isTrue);
    });

    test('string append empty', () {
      final v = stringAppend([s(''), s('abc')]);
      expect(_bytesEqual(stringBytes(v)!, utf8.encode('abc')), isTrue);
      final v2 = stringAppend([s('abc'), s('')]);
      expect(_bytesEqual(stringBytes(v2)!, utf8.encode('abc')), isTrue);
    });

    test('make string past the ceiling is trap overflow', () {
      LispyValue make(int n, int ch, int ceiling) =>
          makeStringWithin([i(n), i(ch)], ceiling);
      expect(() => make(5, 120, 4), throwsA(equals(_overflow())));
      expect(() => make(3, 0xE9, 5), throwsA(equals(_overflow())));
      expect(() => make(maxImmediateInt, 0x1F600, 9223372036854775807),
          throwsA(equals(_overflow())));
      expect(() => make(maxImmediateInt, 120, 9223372036854775807),
          throwsA(equals(_overflow())));
      final v = make(3, 0xE9, 6);
      expect(_bytesEqual(stringBytes(v)!, utf8.encode('ééé')), isTrue);
      expect(make(0, 120, 0), isNotNull);
      for (final ch in [(1 << 32) + 65, -1, 0xD800, 0x110000]) {
        expect(() => make(1, ch, 9), throwsA(isA<TypeError>()),
            reason: '${ch.toRadixString(16)}');
      }
      expect(() => make(-1, 120, 9), throwsA(isA<TypeError>()));
      expect(() => makeString([i(maxImmediateInt), i(120)]),
          throwsA(equals(_overflow())));
      expect(makeString([i(2), i(120)]), isNotNull);
    });

    test('make string builds repeated char', () {
      final v = makeString([i(3), i(120)]);
      expect(_bytesEqual(stringBytes(v)!, utf8.encode('xxx')), isTrue);
    });

    test('make string zero length', () {
      final v = makeString([i(0), i(97)]);
      expect(stringBytes(v)!.length, equals(0));
    });

    test('string eq p equal', () {
      expect(stringEqP([s('abc'), s('abc')]), equals(LispyValue.trueValue));
    });

    test('string eq p not equal', () {
      expect(stringEqP([s('abc'), s('xyz')]), equals(LispyValue.falseValue));
    });

    test('string lt p ordering', () {
      expect(stringLtP([s('abc'), s('abd')]), equals(LispyValue.trueValue));
      expect(stringLtP([s('abd'), s('abc')]), equals(LispyValue.falseValue));
      expect(stringLtP([s('abc'), s('abc')]), equals(LispyValue.falseValue));
    });

    test('string gt p ordering', () {
      expect(stringGtP([s('abd'), s('abc')]), equals(LispyValue.trueValue));
      expect(stringGtP([s('abc'), s('abd')]), equals(LispyValue.falseValue));
    });

    test('number to string positive', () {
      final v = numberToString([i(42)]);
      expect(_bytesEqual(stringBytes(v)!, utf8.encode('42')), isTrue);
    });

    test('number to string negative', () {
      final v = numberToString([i(-7)]);
      expect(_bytesEqual(stringBytes(v)!, utf8.encode('-7')), isTrue);
    });

    test('string to number valid', () {
      expect(stringToNumber([s('42')]), equals(i(42)));
      expect(stringToNumber([s('-7')]), equals(i(-7)));
    });

    test('string to number invalid returns false', () {
      expect(stringToNumber([s('abc')]), equals(LispyValue.falseValue));
      expect(stringToNumber([s('')]), equals(LispyValue.falseValue));
    });

    test('string to symbol and back', () {
      final v = stringToSymbol([s('my-sym')]);
      expect(v.isSymbol(), isTrue);
      final back = symbolToString([v]);
      expect(_bytesEqual(stringBytes(back)!, utf8.encode('my-sym')), isTrue);
    });

    test('char alphabetic p ascii', () {
      expect(charAlphabeticP([i(97)]), equals(LispyValue.trueValue));
      expect(charAlphabeticP([i(90)]), equals(LispyValue.trueValue));
      expect(charAlphabeticP([i(53)]), equals(LispyValue.falseValue));
      expect(charAlphabeticP([i(32)]), equals(LispyValue.falseValue));
    });

    test('char numeric p ascii', () {
      expect(charNumericP([i(48)]), equals(LispyValue.trueValue));
      expect(charNumericP([i(57)]), equals(LispyValue.trueValue));
      expect(charNumericP([i(97)]), equals(LispyValue.falseValue));
    });

    test('char whitespace p various', () {
      expect(charWhitespaceP([i(32)]), equals(LispyValue.trueValue));
      expect(charWhitespaceP([i(10)]), equals(LispyValue.trueValue));
      expect(charWhitespaceP([i(9)]), equals(LispyValue.trueValue));
      expect(charWhitespaceP([i(97)]), equals(LispyValue.falseValue));
    });

    test('char upper lower case', () {
      expect(charUpperCaseP([i(65)]), equals(LispyValue.trueValue));
      expect(charUpperCaseP([i(97)]), equals(LispyValue.falseValue));
      expect(charLowerCaseP([i(97)]), equals(LispyValue.trueValue));
      expect(charLowerCaseP([i(65)]), equals(LispyValue.falseValue));
    });

    test('char upcase downcase ascii', () {
      expect(charUpcase([i(97)]), equals(i(65)));
      expect(charUpcase([i(65)]), equals(i(65)));
      expect(charDowncase([i(65)]), equals(i(97)));
      expect(charDowncase([i(97)]), equals(i(97)));
    });

    test('char to integer is identity', () {
      expect(charToInteger([i(65)]), equals(i(65)));
    });

    test('integer to char is identity', () {
      expect(integerToChar([i(65)]), equals(i(65)));
    });

    test('le basic', () {
      expect(le([i(1), i(2)]), equals(LispyValue.trueValue));
      expect(le([i(2), i(2)]), equals(LispyValue.trueValue));
      expect(le([i(3), i(2)]), equals(LispyValue.falseValue));
    });

    test('ge basic', () {
      expect(ge([i(2), i(1)]), equals(LispyValue.trueValue));
      expect(ge([i(2), i(2)]), equals(LispyValue.trueValue));
      expect(ge([i(1), i(2)]), equals(LispyValue.falseValue));
    });

    test('le ge reject wrong arity', () {
      expect(() => le([i(1)]), throwsA(isA<RuntimeError>()));
      expect(() => ge([i(1), i(2), i(3)]), throwsA(isA<RuntimeError>()));
    });

    test('quotient basic', () {
      expect(quotient([i(13), i(4)]), equals(i(3)));
      expect(quotient([i(-13), i(4)]), equals(i(-3)));
      expect(quotient([i(13), i(-4)]), equals(i(-3)));
      expect(quotient([i(-13), i(-4)]), equals(i(3)));
    });

    test('quotient by zero errors', () {
      expect(() => quotient([i(7), i(0)]), throwsA(isA<RuntimeError>()));
    });

    test('remainder basic', () {
      expect(remainder([i(13), i(4)]), equals(i(1)));
      expect(remainder([i(-13), i(4)]), equals(i(-1)));
      expect(remainder([i(13), i(-4)]), equals(i(1)));
      expect(remainder([i(-13), i(-4)]), equals(i(-1)));
    });

    test('remainder by zero errors', () {
      expect(() => remainder([i(5), i(0)]), throwsA(isA<RuntimeError>()));
    });

    test('modulo basic', () {
      expect(modulo([i(13), i(4)]), equals(i(1)));
      expect(modulo([i(-13), i(4)]), equals(i(3)));
      expect(modulo([i(13), i(-4)]), equals(i(-3)));
      expect(modulo([i(-13), i(-4)]), equals(i(-1)));
    });

    test('modulo by zero errors', () {
      expect(() => modulo([i(7), i(0)]), throwsA(isA<RuntimeError>()));
    });

    test('boolean p true for bools', () {
      expect(booleanP([LispyValue.trueValue]), equals(LispyValue.trueValue));
      expect(booleanP([LispyValue.falseValue]), equals(LispyValue.trueValue));
      expect(booleanP([LispyValue.nil]), equals(LispyValue.falseValue));
      expect(booleanP([i(0)]), equals(LispyValue.falseValue));
    });

    test('not returns logical inverse', () {
      expect(not([LispyValue.falseValue]), equals(LispyValue.trueValue));
      expect(not([LispyValue.nil]), equals(LispyValue.trueValue));
      expect(not([LispyValue.trueValue]), equals(LispyValue.falseValue));
      expect(not([i(0)]), equals(LispyValue.falseValue));
      expect(not([i(42)]), equals(LispyValue.falseValue));
    });

    test('not rejects wrong arity', () {
      expect(() => not([]), throwsA(isA<RuntimeError>()));
      expect(() => not([LispyValue.trueValue, LispyValue.falseValue]),
          throwsA(isA<RuntimeError>()));
    });

    test('equal p integers by value', () {
      expect(equalP([i(7), i(7)]), equals(LispyValue.trueValue));
      expect(equalP([i(7), i(8)]), equals(LispyValue.falseValue));
    });

    test('equal p strings by content', () {
      expect(equalP([s('abc'), s('abc')]), equals(LispyValue.trueValue));
      expect(equalP([s('abc'), s('xyz')]), equals(LispyValue.falseValue));
    });

    test('equal p lists structurally', () {
      final a = allocCons(i(1), i(2));
      final b = allocCons(i(1), i(2));
      expect(equalP([a, b]), equals(LispyValue.trueValue));
      final xs = allocCons(i(1), allocCons(i(2), LispyValue.nil));
      final ys = allocCons(i(1), allocCons(i(3), LispyValue.nil));
      expect(equalP([xs, ys]), equals(LispyValue.falseValue));
    });

    test('equal p symbols by identity', () {
      final idA = intern('alpha');
      final idB = intern('beta');
      final sa = LispyValue.symbol(idA);
      final sb = LispyValue.symbol(idB);
      expect(equalP([sa, sa]), equals(LispyValue.trueValue));
      expect(equalP([sa, sb]), equals(LispyValue.falseValue));
    });

    test('list builds proper list', () {
      final v = list([i(1), i(2), i(3)]);
      expect(builtins.car([v]), equals(i(1)));
      final tl = builtins.cdr([v]);
      expect(builtins.car([tl]), equals(i(2)));
      final ttl = builtins.cdr([tl]);
      expect(builtins.car([ttl]), equals(i(3)));
      expect(builtins.cdr([ttl]).isNil(), isTrue);
    });

    test('list empty is nil', () {
      expect(list([]), equals(LispyValue.nil));
    });

    test('list p proper list is true', () {
      final lst = list([i(1), i(2), i(3)]);
      expect(listP([lst]), equals(LispyValue.trueValue));
      expect(listP([LispyValue.nil]), equals(LispyValue.trueValue));
    });

    test('list p dotted pair is false', () {
      final pair = allocCons(i(1), i(2));
      expect(listP([pair]), equals(LispyValue.falseValue));
      expect(listP([i(42)]), equals(LispyValue.falseValue));
    });

    test('length of proper list', () {
      final lst = list([i(10), i(20), i(30)]);
      expect(length([lst]), equals(i(3)));
      expect(length([LispyValue.nil]), equals(i(0)));
    });

    test('length of non list errors', () {
      final dotted = allocCons(i(1), i(2));
      expect(() => length([dotted]), throwsA(isA<RuntimeError>()));
    });

    test('append two lists', () {
      final a = list([i(1), i(2)]);
      final b = list([i(3), i(4)]);
      final result = append([a, b]);
      expect(length([result]), equals(i(4)));
      expect(listRef([result, i(0)]), equals(i(1)));
      expect(listRef([result, i(3)]), equals(i(4)));
    });

    test('append empty first', () {
      final b = list([i(1), i(2)]);
      final result = append([LispyValue.nil, b]);
      expect(length([result]), equals(i(2)));
    });

    test('reverse reverses', () {
      final lst = list([i(1), i(2), i(3)]);
      final rev = reverse([lst]);
      expect(listRef([rev, i(0)]), equals(i(3)));
      expect(listRef([rev, i(1)]), equals(i(2)));
      expect(listRef([rev, i(2)]), equals(i(1)));
    });

    test('reverse empty is nil', () {
      expect(reverse([LispyValue.nil]), equals(LispyValue.nil));
    });

    test('list ref indexes correctly', () {
      final lst = list([i(10), i(20), i(30)]);
      expect(listRef([lst, i(0)]), equals(i(10)));
      expect(listRef([lst, i(1)]), equals(i(20)));
      expect(listRef([lst, i(2)]), equals(i(30)));
    });

    test('list ref out of bounds errors', () {
      final lst = list([i(1)]);
      expect(() => listRef([lst, i(1)]), throwsA(isA<RuntimeError>()));
      expect(() => listRef([lst, i(-1)]), throwsA(isA<RuntimeError>()));
    });

    test('assoc finds key', () {
      final symA = LispyValue.symbol(intern('a'));
      final symB = LispyValue.symbol(intern('b'));
      final symC = LispyValue.symbol(intern('c'));
      final alist = list([
        allocCons(i(1), symA),
        allocCons(i(2), symB),
        allocCons(i(3), symC),
      ]);
      final found = assoc([i(2), alist]);
      expect(isCons(found), isTrue);
      expect(car(found), equals(i(2)));
      expect(cdr(found), equals(symB));
    });

    test('assoc not found returns false', () {
      final pair = allocCons(i(1), LispyValue.symbol(intern('x')));
      final alist = list([pair]);
      expect(assoc([i(99), alist]), equals(LispyValue.falseValue));
    });

    test('assoc empty alist returns false', () {
      expect(assoc([i(1), LispyValue.nil]), equals(LispyValue.falseValue));
    });

    test('symbol append combines names', () {
      final foo = LispyValue.symbol(intern('foo'));
      final bar = LispyValue.symbol(intern('bar'));
      final result = symbolAppend([foo, bar]);
      expect(result.isSymbol(), isTrue);
      final id = result.asSymbol()!;
      final name = nameOf(id)!;
      expect(name, equals('foobar'));
    });

    test('symbol append rejects non symbol', () {
      final foo = LispyValue.symbol(intern('foo'));
      expect(() => symbolAppend([foo, i(1)]), throwsA(isA<RuntimeError>()));
      expect(() => symbolAppend([i(1), foo]), throwsA(isA<RuntimeError>()));
    });

    test('symbol append rejects wrong arity', () {
      final foo = LispyValue.symbol(intern('foo'));
      expect(() => symbolAppend([foo]), throwsA(isA<RuntimeError>()));
      expect(() => symbolAppend([]), throwsA(isA<RuntimeError>()));
    });
  });
}
