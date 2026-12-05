/// Edge cases the reference suite does not pin: every error
/// value with its exact text, tokenizer corners, lexing edges,
/// sort/term arity errors, quantifier precedence, and exact writer
/// output.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart'
    as ins;
import 'package:coding_adventures_smt_lib_format/smt_lib_format.dart';
import 'package:test/test.dart';

final _minI128 = -(BigInt.one << 127);
final _maxI128 = (BigInt.one << 127) - BigInt.one;

/// Reads [text], expecting a [SmtLibError] of type [T].
T _fails<T extends SmtLibError>(String text) {
  try {
    read(text);
  } on T catch (e) {
    return e;
  }
  fail('expected $T from `$text`');
}

void main() {
  group('error values', () {
    test('errors compare hash and print', () {
      expect(const SmtLibUnexpectedEof(), equals(const SmtLibUnexpectedEof()));
      expect(const SmtLibUnexpectedEof().hashCode, equals(0xE0F));
      expect(const SmtLibUnexpectedCloseParen(offset: 3),
          equals(const SmtLibUnexpectedCloseParen(offset: 3)));
      expect(const SmtLibUnexpectedCloseParen(offset: 3),
          isNot(equals(const SmtLibUnexpectedCloseParen(offset: 4))));
      expect(const SmtLibUnexpectedCloseParen(offset: 3).hashCode,
          equals(const SmtLibUnexpectedCloseParen(offset: 3).hashCode));
      expect(const SmtLibUnexpectedCloseParen(offset: 3).toString(),
          equals('unexpected `)` at byte offset 3'));
      expect(const SmtLibBadString('m'), equals(const SmtLibBadString('m')));
      expect(const SmtLibBadString('m').toString(),
          equals('bad string literal: m'));
      expect(const SmtLibBadString('m').hashCode, equals('m'.hashCode));
      expect(const SmtLibBadInt('m'), equals(const SmtLibBadInt('m')));
      expect(const SmtLibBadInt('m').toString(),
          equals('bad integer literal `m`'));
      expect(const SmtLibBadInt('m').hashCode, equals('m'.hashCode));
      expect(const SmtLibBadCommand(command: 'c', detail: 'd'),
          equals(const SmtLibBadCommand(command: 'c', detail: 'd')));
      expect(const SmtLibBadCommand(command: 'c', detail: 'd'),
          isNot(equals(const SmtLibBadCommand(command: 'c', detail: 'e'))));
      expect(const SmtLibBadCommand(command: 'c', detail: 'd').toString(),
          equals('bad arguments to `c`: d'));
      expect(const SmtLibBadCommand(command: 'c', detail: 'd').hashCode,
          equals(Object.hash('c', 'd')));
      expect(const SmtLibUnknownCommand('c'),
          equals(const SmtLibUnknownCommand('c')));
      expect(const SmtLibUnknownCommand('c').hashCode, equals('c'.hashCode));
      expect(const SmtLibBadSort('s'), equals(const SmtLibBadSort('s')));
      expect(const SmtLibBadSort('s').toString(), equals('unknown sort `s`'));
      expect(const SmtLibBadSort('s').hashCode, equals('s'.hashCode));
      expect(const SmtLibBadLogic('l'), equals(const SmtLibBadLogic('l')));
      expect(const SmtLibBadLogic('l').toString(), equals('unknown logic `l`'));
      expect(const SmtLibBadLogic('l').hashCode, equals('l'.hashCode));
      expect(const SmtLibBadTerm('t'), equals(const SmtLibBadTerm('t')));
      expect(const SmtLibBadTerm('t').toString(), equals('bad term: t'));
      expect(const SmtLibBadTerm('t').hashCode, equals('t'.hashCode));
      expect(SmtLibProgram(const ins.UnmatchedPop(index: 0)),
          equals(SmtLibProgram(const ins.UnmatchedPop(index: 0))));
      expect(SmtLibProgram(const ins.UnmatchedPop(index: 0)).toString(),
          equals(const ins.UnmatchedPop(index: 0).toString()));
      expect(SmtLibProgram(const ins.UnmatchedPop(index: 0)).hashCode,
          equals(const ins.UnmatchedPop(index: 0).hashCode));
      expect(const SmtLibTooDeep(depth: 1, max: 0),
          equals(const SmtLibTooDeep(depth: 1, max: 0)));
      expect(const SmtLibTooDeep(depth: 1, max: 0),
          isNot(equals(const SmtLibTooDeep(depth: 2, max: 0))));
      expect(const SmtLibTooDeep(depth: 1, max: 0).hashCode,
          equals(Object.hash(1, 0)));
      // Distinct variants never compare equal.
      expect(const SmtLibBadInt('x'), isNot(equals(const SmtLibBadTerm('x'))));
      expect(const SmtLibUnexpectedEof(),
          isNot(equals(const SmtLibUnknownCommand('eof'))));
    });

    test('default max depth is 1024', () {
      expect(defaultMaxDepth, equals(1024));
    });
  });

  group('tokenizer corners', () {
    test('comments run to end of line or input', () {
      final p = read('; full line comment\n(check-sat) ; trailing');
      expect(p.instructions(), equals([const ins.CheckSat()]));
      final q = read('(check-sat);no newline at end');
      expect(q.instructions(), equals([const ins.CheckSat()]));
    });

    test('all four whitespaces separate', () {
      final p = read('(check-sat)\t(get-model)\r\n(reset)');
      expect(p.instructions().length, equals(3));
    });

    test('backslash escapes in strings', () {
      final p = read(r'(echo "a\"b\\c\nd\te")');
      expect(p.instructions()[0], equals(const ins.Echo(msg: 'a"b\\c\nd\te')));
    });

    test('unknown escape errors with the byte', () {
      final e = _fails<SmtLibBadString>(r'(echo "a\qb")');
      expect(e.message, equals(r'unknown escape `\q`'));
    });

    test('unterminated escape errors', () {
      final e = _fails<SmtLibBadString>('(echo "ab\\');
      expect(e.message, equals('unterminated escape'));
    });

    test('unterminated string errors', () {
      final e = _fails<SmtLibBadString>('(echo "abc');
      expect(e.message, equals('unterminated string literal'));
    });

    test('raw newlines survive inside strings', () {
      final p = read('(echo "a\nb")');
      expect(p.instructions()[0], equals(const ins.Echo(msg: 'a\nb')));
    });

    test('lone surrogates fail closed', () {
      final text = '(echo "${String.fromCharCode(0xD800)}")';
      final e = _fails<SmtLibBadString>(text);
      expect(e.message, contains('U+D800'));
    });

    test('close paren offset is exact', () {
      final e = _fails<SmtLibUnexpectedCloseParen>('(check-sat))');
      expect(e.offset, equals(11));
      expect(e.toString(), equals('unexpected `)` at byte offset 11'));
    });

    test('boms survive as ordinary characters', () {
      // A BOM starting a slice is kept (utf8.decode would strip it).
      final bom = String.fromCharCode(0xFEFF);
      final e = _fails<SmtLibUnknownCommand>('(${bom}get-unsat-core)');
      expect(e.command, equals('${bom}get-unsat-core'));
      final p = read('(echo "${bom}hi")');
      expect(p.instructions()[0], equals(ins.Echo(msg: '${bom}hi')));
      // Round-trip through write preserves the BOM too.
      expect(read(write(p)), equals(p));
    });

    test('offsets count bytes past multibyte text', () {
      // 'é' is two UTF-8 bytes; the stray paren sits at byte 12
      // (character 11).
      final e = _fails<SmtLibUnexpectedCloseParen>('(echo "é") )');
      expect(e.offset, equals(12));
    });
  });

  group('lexing edges', () {
    test('signed integers and lone signs', () {
      var p = read('(assert (= x +5))');
      expect(((p.instructions()[0] as ins.Assert).pred as core.PEq).b,
          equals(core.PInt(BigInt.from(5))));
      // Lone signs lex as symbols (variables), which program
      // validation then rejects as reserved tokens.
      expect(() => read('(assert (= + -))'), throwsA(isA<SmtLibProgram>()));
    });

    test('out of range integers become symbols', () {
      // 2^127 does not fit in i128: the atom is a variable.
      final p = read('(assert (= ${_maxI128 + BigInt.one} x))');
      final eq = (p.instructions()[0] as ins.Assert).pred as core.PEq;
      expect(eq.a, isA<core.PVar>());
      // i128::MIN itself fits.
      final q = read('(assert (= $_minI128 x))');
      final eq2 = (q.instructions()[0] as ins.Assert).pred as core.PEq;
      expect(eq2.a, equals(core.PInt(_minI128)));
    });

    test('decimal shapes', () {
      // `1.` / `.5` / `1.2.3` / `-1.5` are symbols, not decimals.
      for (final s in ['1.', '.5', '1.2.3', '-1.5']) {
        final p = read('(assert (= $s x))');
        final eq = (p.instructions()[0] as ins.Assert).pred as core.PEq;
        expect(eq.a, equals(core.PVar(s)), reason: s);
      }
      // Leading zeros are fine.
      final p = read('(assert (= 007 x))');
      final eq = (p.instructions()[0] as ins.Assert).pred as core.PEq;
      expect(eq.a, equals(core.PInt(BigInt.from(7))));
    });

    test('decimal overflow in each part', () {
      // Integer part overflows i128.
      expect(() => read('(assert (= ${'9' * 40}.0 x))'),
          throwsA(isA<SmtLibBadInt>()));
      // Fraction part overflows i128.
      expect(() => read('(assert (= 0.${'9' * 40} x))'),
          throwsA(isA<SmtLibBadInt>()));
      // Tiny value, huge scale: 10^39 overflows the power.
      expect(() => read("(assert (= 0.${'0' * 38}1 x))"),
          throwsA(isA<SmtLibBadInt>()));
      // Parts fit but int*10^len + frac does not.
      expect(() => read('(assert (= $_maxI128.1 x))'),
          throwsA(isA<SmtLibBadInt>()));
    });
  });

  group('command shapes', () {
    test('top level must be a symbol-headed list', () {
      var e = _fails<SmtLibBadCommand>('foo');
      expect(e.command, equals('<top-level>'));
      expect(e.detail, equals('expected a list'));
      expect(() => read('()'), throwsA(isA<SmtLibUnexpectedEof>()));
      e = _fails<SmtLibBadCommand>('(5)');
      expect(e.command, equals('<unknown>'));
      e = _fails<SmtLibBadCommand>('((check-sat))');
      expect(e.command, equals('<unknown>'));
    });

    test('empty and comment-only inputs give empty programs', () {
      expect(read('').instructions(), isEmpty);
      expect(read('  \t\n; nothing here').instructions(), isEmpty);
    });

    test('command arities', () {
      _fails<SmtLibBadCommand>('(check-sat x)');
      _fails<SmtLibBadCommand>('(get-model x)');
      _fails<SmtLibBadCommand>('(get-unsat-core x)');
      _fails<SmtLibBadCommand>('(reset x)');
      _fails<SmtLibBadCommand>('(set-logic QF_LIA QF_LIA)');
      _fails<SmtLibBadCommand>('(set-logic (x))');
      _fails<SmtLibBadCommand>('(assert)');
      _fails<SmtLibBadCommand>('(assert a b)');
      _fails<SmtLibBadCommand>('(declare-const x)');
      _fails<SmtLibBadCommand>('(declare-fun f (Int))');
      _fails<SmtLibBadCommand>('(echo)');
      _fails<SmtLibBadCommand>('(echo "a" "b")');
      _fails<SmtLibBadCommand>('(set-option :a)');
    });

    test('non-symbol names', () {
      _fails<SmtLibBadCommand>('(declare-const 5 Int)');
      _fails<SmtLibBadCommand>('(declare-fun 5 () Int)');
    });

    test('declare-fun needs a sort list', () {
      final e = _fails<SmtLibBadCommand>('(declare-fun f Int Int)');
      expect(e.detail, equals('second arg must be a (sort sort ...) list'));
    });

    test('echo needs a string', () {
      final e = _fails<SmtLibBadCommand>('(echo x)');
      expect(e.detail, equals('argument must be a string literal'));
    });

    test('set-option keys values and ranges', () {
      // A bare symbol key is accepted (colon optional).
      var p = read('(set-option produce-models false)');
      expect(
          p.instructions()[0],
          equals(const ins.SetOption(
              key: 'produce-models', value: ins.OptionBool(false))));
      // Integer values, including i64 extremes.
      p = read('(set-option :a 9223372036854775807)');
      expect((p.instructions()[0] as ins.SetOption).value,
          equals(const ins.OptionInt(9223372036854775807)));
      p = read('(set-option :a -9223372036854775808)');
      expect((p.instructions()[0] as ins.SetOption).value,
          equals(const ins.OptionInt(-9223372036854775808)));
      // Past i64: bad command with the value in the message.
      final e = _fails<SmtLibBadCommand>('(set-option :a 9223372036854775808)');
      expect(e.detail, contains("doesn't fit in i64"));
      // Bad shapes.
      _fails<SmtLibBadCommand>('(set-option ("k") true)');
      _fails<SmtLibBadCommand>('(set-option 5 true)');
      _fails<SmtLibBadCommand>('(set-option :a 1.5)');
      _fails<SmtLibBadCommand>('(set-option :a (x))');
    });

    test('push pop counts', () {
      // Bare push/pop default to one scope.
      var p = read('(push)(pop)');
      expect(p.instructions(),
          equals([const ins.PushScope(), const ins.PopScope()]));
      // Zero is legal and emits nothing.
      p = read('(push 0)(check-sat)');
      expect(p.instructions(), equals([const ins.CheckSat()]));
      // 10,000 is the cap; 10,001 is out of range.
      p = read('(push 10000)');
      expect(p.instructions().length, equals(10000));
      var e = _fails<SmtLibBadCommand>('(push 10001)');
      expect(e.detail, contains('out of range [0, 10_000]'));
      e = _fails<SmtLibBadCommand>('(pop -1)');
      expect(e.command, equals('pop'));
      e = _fails<SmtLibBadCommand>('(push x)');
      expect(e.detail, equals('argument must be an integer count'));
      e = _fails<SmtLibBadCommand>('(push 1 2)');
      expect(e.detail, equals('expected 0 or 1 args, got 2'));
    });

    test('reserved identifiers fail program validation', () {
      expect(
          () => read('(declare-const and Int)'), throwsA(isA<SmtLibProgram>()));
    });

    test('exit and set-info are skipped anywhere', () {
      final p = read('(exit)(set-info :a b)(check-sat)(exit)');
      expect(p.instructions(), equals([const ins.CheckSat()]));
    });
  });

  group('sort shapes', () {
    test('indexed identifier misshapes', () {
      var e = _fails<SmtLibBadSort>('(declare-const v (_))');
      expect(e.message, equals('(_) needs an identifier'));
      e = _fails<SmtLibBadSort>('(declare-const v (_ Foo))');
      expect(e.message, equals('(_ Foo)'));
      e = _fails<SmtLibBadSort>('(declare-const v (_ BitVec))');
      expect(e.message, equals('(_ BitVec) needs width'));
      e = _fails<SmtLibBadSort>('(declare-const v (_ BitVec 8 9))');
      expect(e.message, equals('(_ BitVec) takes 1 arg'));
      e = _fails<SmtLibBadSort>('(declare-const v (_ BitVec x))');
      expect(e.message, equals('(_ BitVec) width must be an integer'));
      e = _fails<SmtLibBadSort>('(declare-const v (_ BitVec -1))');
      expect(e.message, contains('out of u32 range'));
      e = _fails<SmtLibBadSort>('(declare-const v (_ BitVec 4294967296))');
      expect(e.message, contains('out of u32 range'));
      // u32::MAX is accepted; 0 is accepted (no width validation).
      var p = read('(declare-const v (_ BitVec 4294967295))');
      expect((p.instructions()[0] as ins.DeclareVar).sort,
          equals(const core.SortBitVec(4294967295)));
      p = read('(declare-const v (_ BitVec 0))');
      expect((p.instructions()[0] as ins.DeclareVar).sort,
          equals(const core.SortBitVec(0)));
    });

    test('array misshapes', () {
      var e = _fails<SmtLibBadSort>('(declare-const a (Array))');
      expect(e.message, equals('(Array) needs idx sort'));
      e = _fails<SmtLibBadSort>('(declare-const a (Array Int))');
      expect(e.message, equals('(Array) needs val sort'));
      e = _fails<SmtLibBadSort>('(declare-const a (Array Int Bool X))');
      expect(e.message, equals('(Array) takes 2 args'));
    });

    test('non-symbol atoms are not sorts', () {
      _fails<SmtLibBadSort>('(declare-const v 5)');
      _fails<SmtLibBadSort>('(declare-const v 1.5)');
      _fails<SmtLibBadSort>('(declare-const v "s")');
      _fails<SmtLibBadSort>('(declare-const v :k)');
      _fails<SmtLibBadSort>('(declare-const v ())');
      _fails<SmtLibBadSort>('(declare-const v (Foo))');
      final e = _fails<SmtLibBadCommand>('(declare-const v ((x)))');
      expect(e.command, equals('sort'));
    });
  });

  group('term shapes', () {
    core.Predicate termOf(String text) =>
        (read('(assert $text)').instructions()[0] as ins.Assert).pred;

    test('empty and headless lists', () {
      _fails<SmtLibBadTerm>('(assert ())');
      _fails<SmtLibBadTerm>('(assert ((x)))');
      _fails<SmtLibBadTerm>('(assert (5 x))');
    });

    test('strings and keywords are not terms', () {
      _fails<SmtLibBadTerm>('(assert "s")');
      _fails<SmtLibBadTerm>('(assert :k)');
    });

    test('connective arities', () {
      // Empty and/or are legal (identity elements).
      expect(termOf('(and)'), equals(core.PAnd([])));
      expect(termOf('(or)'), equals(core.POr([])));
      _fails<SmtLibBadTerm>('(assert (not))');
      _fails<SmtLibBadTerm>('(assert (not a b))');
      _fails<SmtLibBadTerm>('(assert (=> a))');
      _fails<SmtLibBadTerm>('(assert (= a b c))');
      _fails<SmtLibBadTerm>('(assert (distinct a))');
      _fails<SmtLibBadTerm>('(assert (<= a b c))');
      _fails<SmtLibBadTerm>('(assert (ite a b))');
      _fails<SmtLibBadTerm>('(assert (select a))');
      _fails<SmtLibBadTerm>('(assert (store a b))');
      // `!=` is accepted as NEq.
      expect(termOf('(!= a b)'),
          equals(core.PNEq(core.PVar('a'), core.PVar('b'))));
    });

    test('unary minus corners', () {
      // On a variable: 0 - x.
      expect(termOf('(- x)'),
          equals(core.PSub(core.PInt(BigInt.zero), core.PVar('x'))));
      // On a decimal: negate the rational.
      expect(
          termOf('(- 1.5)'),
          equals(
              core.PReal(core.Rational.of(BigInt.from(-3), BigInt.from(2)))));
      // Zero and two args.
      _fails<SmtLibBadTerm>('(assert (-))');
      _fails<SmtLibBadTerm>('(assert (- a b c))');
      // Negating i128::MIN fails, not wraps.
      final e = _fails<SmtLibBadInt>('(assert (- $_minI128))');
      expect(e.message, contains('overflows i128'));
    });

    test('star wants an integer coefficient', () {
      expect(termOf('(* 3 x)'),
          equals(core.PMul(coef: BigInt.from(3), term: core.PVar('x'))));
      expect(termOf('(* (- 3) x)'),
          equals(core.PMul(coef: BigInt.from(-3), term: core.PVar('x'))));
      _fails<SmtLibBadTerm>('(assert (* 2))');
      _fails<SmtLibBadTerm>('(assert (* x y))');
      _fails<SmtLibBadTerm>('(assert (* (- x) y))');
      _fails<SmtLibBadTerm>('(assert (* (- 1 2) y))');
      _fails<SmtLibBadTerm>('(assert (* ((f) 5) y))');
      final e = _fails<SmtLibBadTerm>('(assert (* (- $_minI128) x))');
      expect(e.message, contains('coefficient overflows i128'));
    });

    test('slash wants two integer literals', () {
      expect(termOf('(/ 6 3)'),
          equals(core.PReal(core.Rational.of(BigInt.from(2), BigInt.one))));
      _fails<SmtLibBadTerm>('(assert (/ 1))');
      // Non-literal operands: the literal-shape error wins over
      // division-by-zero (the operands are parsed first).
      final e = _fails<SmtLibBadTerm>('(assert (/ x 0))');
      expect(e.message, contains('only accepts integer literals'));
    });

    test('unknown heads become applications', () {
      expect(
          termOf('(f x 1)'),
          equals(core.PApply(
              f: 'f', args: [core.PVar('x'), core.PInt(BigInt.one)])));
      // Even `_` alone is just a function name in term position.
      expect(
          termOf('(_ x)'), equals(core.PApply(f: '_', args: [core.PVar('x')])));
    });

    test('quantifier shapes', () {
      _fails<SmtLibBadTerm>('(assert (forall x b))');
      _fails<SmtLibBadTerm>('(assert (forall () b))');
      _fails<SmtLibBadTerm>('(assert (forall ((x)) b))');
      _fails<SmtLibBadTerm>('(assert (forall (x) b))');
      _fails<SmtLibBadTerm>('(assert (forall ((x Int) (y)) b))');
      final e = _fails<SmtLibBadCommand>('(assert (forall (((5) Int)) b))');
      expect(e.command, equals('binder'));
      _fails<SmtLibBadTerm>('(assert (exists ((x Int)) a b))');
    });

    test('body errors precede binder errors', () {
      // The body is parsed before the binders are validated.
      final e = _fails<SmtLibBadTerm>('(assert (forall (x) "s"))');
      expect(e.message, equals('string literal in term'));
    });
  });

  group('writer output', () {
    test('write pins exact command texts', () {
      final p = ins.Program([
        const ins.SetLogic(logic: core.Logic.QF_BV),
        const ins.DeclareVar(name: 'v', sort: core.SortBitVec(8)),
        ins.DeclareFn(
            name: 'f',
            argSorts: [const core.SortInt()],
            retSort: const core.SortBool()),
        const ins.PushScope(),
        const ins.PopScope(),
        const ins.SetOption(key: ':x', value: ins.OptionInt(3)),
        const ins.SetOption(key: ':s', value: ins.OptionStr('a"b')),
        const ins.Echo(msg: 'tab\there'),
        const ins.Echo(msg: 'new\nline'),
      ]);
      expect(
          write(p),
          equals('(set-logic QF_BV)\n'
              '(declare-const v (_ BitVec 8))\n'
              '(declare-fun f (Int) Bool)\n'
              '(push 1)\n'
              '(pop 1)\n'
              '(set-option :x 3)\n'
              '(set-option :s "a\\"b")\n'
              '(echo "tab\\there")\n'
              '(echo "new\\nline")'));
    });

    test('write pins exact term texts', () {
      String w(core.Predicate pred) =>
          write(ins.Program([ins.Assert(pred: pred)]));
      expect(w(core.PInt(_minI128)), equals('(assert (- ${-_minI128}))'));
      expect(w(core.PMul(coef: BigInt.from(-3), term: core.PVar('x'))),
          equals('(assert (* (- 3) x))'));
      expect(w(core.PReal(core.Rational.of(BigInt.from(3), BigInt.from(4)))),
          equals('(assert (/ 3 4))'));
      expect(w(core.PReal(core.Rational.of(BigInt.from(2), BigInt.one))),
          equals('(assert 2.0)'));
      expect(w(core.PReal(core.Rational.of(BigInt.from(-3), BigInt.one))),
          equals('(assert (- 3.0))'));
      // Iff prints as `=` (documented lossy corner).
      expect(w(core.PIff(const core.PBool(true), const core.PBool(false))),
          equals('(assert (= true false))'));
      expect(w(core.PNEq(core.PVar('a'), core.PVar('b'))),
          equals('(assert (distinct a b))'));
      expect(
          w(core.PForall(
              variable: 'x', sort: const core.SortInt(), body: core.PVar('x'))),
          equals('(assert (forall ((x Int)) x))'));
      expect(write(ins.Program([])), equals(''));
    });

    test('depth cap boundary', () {
      // maxDepth 0 rejects even a single list.
      expect(() => readWithLimit('(check-sat)', 0),
          throwsA(equals(const SmtLibTooDeep(depth: 1, max: 0))));
    });
  });
}
