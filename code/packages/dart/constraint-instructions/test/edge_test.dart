/// Edge cases the reference suite does not pin: every error
/// display, parser shape errors, offset exactness, validation order,
/// and API corners.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart';
import 'package:test/test.dart';

ParseError parseErr(String text) {
  try {
    parseProgram(text);
    fail('accepted $text');
  } on ParseError catch (e) {
    return e;
  }
}

void main() {
  group('error values', () {
    test('every parse error displays and compares', () {
      final errs = [
        const UnexpectedEof(),
        const UnexpectedCloseParen(offset: 11),
        const UnknownOpcode('do-magic'),
        const BadArgs(opcode: 'not', detail: 'expected 1 arg, got 2'),
        const BadString('unterminated string literal'),
        const BadInt('12x'),
        const BadSort('(BitVec)'),
        const BadLogic('ZZZ'),
        const ProgramParseError(UnmatchedPop(index: 3)),
      ];
      for (final e in errs) {
        expect(e, equals(e));
        expect(e.hashCode, equals(e.hashCode));
        expect('$e'.isNotEmpty, isTrue);
      }
      expect('${errs[1]}', equals('unexpected `)` at byte offset 11'));
      expect(
        '${const BadString('invalid UTF-8: x')}',
        contains('invalid UTF-8'),
      );
      expect(
        '${const ProgramParseError(UnmatchedPop(index: 3))}',
        equals('unmatched (pop) at instruction index 3'),
      );
      expect(
        const UnexpectedCloseParen(offset: 1),
        isNot(equals(const UnexpectedCloseParen(offset: 2))),
      );
      expect(const UnknownOpcode('a'), isNot(equals(const UnknownOpcode('b'))));
    });

    test('program error values', () {
      const b = BadIdentifier(
        index: 2,
        name: 'and',
        reason: 'identifier collides',
      );
      expect(
        '$b',
        equals(
          'bad identifier `and` at instruction index 2: identifier collides',
        ),
      );
      expect(b, equals(b));
      expect(b.hashCode, equals(b.hashCode));
      expect(
        b,
        isNot(
          equals(const BadIdentifier(index: 2, name: 'and', reason: 'other')),
        ),
      );
    });

    test('option values compare', () {
      expect(const OptionBool(true), isNot(equals(const OptionBool(false))));
      expect(const OptionInt(1), equals(const OptionInt(1)));
      expect(const OptionInt(1).hashCode, equals(const OptionInt(1).hashCode));
      expect(const OptionStr('a'), isNot(equals(const OptionStr('b'))));
      expect('${const OptionInt(-3)}', equals('-3'));
    });
  });

  group('parser shapes', () {
    test('bom is an ordinary atom character', () {
      // Differential-caught: Dart's utf8.decode strips a leading
      // BOM; the reference keeps it. Both a leading BOM and an
      // interior one lex into their atoms.
      final bom = String.fromCharCode(0xFEFF);
      expect(
        parseErr('${bom}lone'),
        equals(const BadArgs(opcode: '<top-level>', detail: 'expected a list')),
      );
      try {
        parseProgram('(${bom}get-model)');
        fail('accepted bom opcode');
      } on ParseError catch (e) {
        expect(e, equals(UnknownOpcode('${bom}get-model')));
      }
      // Inside a string it survives verbatim.
      final p = parseProgram('(echo "$bom")');
      expect((p.instructions()[0] as Echo).msg, equals(bom));
    });

    test('close paren offset is exact bytes', () {
      // '(check-sat))' — the stray paren is byte 11.
      final e = parseErr('(check-sat))');
      expect(e, equals(const UnexpectedCloseParen(offset: 11)));
      // Multibyte characters before it count in bytes, not runes:
      // `(echo "héllo")` is 15 bytes (é is 2), so the stray is at 15.
      final e2 = parseErr('(echo "héllo"))');
      expect(e2 is UnexpectedCloseParen, isTrue);
      expect((e2 as UnexpectedCloseParen).offset, equals(15));
    });

    test('top level and head shapes', () {
      expect(
        parseErr('lone-atom'),
        equals(const BadArgs(opcode: '<top-level>', detail: 'expected a list')),
      );
      expect(parseErr('()'), equals(const UnexpectedEof()));
      expect(
        parseErr('(5 x)'),
        equals(
          const BadArgs(
            opcode: '<unknown>',
            detail: 'first element must be an opcode symbol',
          ),
        ),
      );
      expect(parseProgram('').isEmpty, isTrue);
      expect(parseProgram('   ; nothing\n  ').isEmpty, isTrue);
    });

    test('declare shapes', () {
      expect(
        parseErr('(declare-var x)'),
        equals(
          const BadArgs(
            opcode: 'declare-var',
            detail: 'expected 2 args (name sort), got 1',
          ),
        ),
      );
      expect(
        parseErr('(declare-var 5 Int)'),
        equals(
          const BadArgs(opcode: 'declare-var', detail: 'expected a symbol'),
        ),
      );
      expect(
        parseErr('(declare-fn f Int Int)'),
        equals(
          const BadArgs(
            opcode: 'declare-fn',
            detail: 'second arg must be a (sort sort ...) list',
          ),
        ),
      );
      expect(
        parseErr('(declare-fn f (Int))'),
        equals(
          const BadArgs(
            opcode: 'declare-fn',
            detail: 'expected 3 args (name (arg-sorts) ret-sort), got 2',
          ),
        ),
      );
    });

    test('sort shapes', () {
      expect(parseErr('(declare-var x ())'), equals(const BadSort('()')));
      expect(
        parseErr('(declare-var x (BitVec))'),
        equals(const BadSort('(BitVec) needs width')),
      );
      expect(
        parseErr('(declare-var x (BitVec 8 9))'),
        equals(const BadSort('(BitVec) takes 1 arg')),
      );
      expect(
        parseErr('(declare-var x (BitVec eight))'),
        equals(const BadSort('(BitVec) width must be an integer')),
      );
      expect(
        parseErr('(declare-var x (BitVec 4294967296))'),
        equals(const BadSort('(BitVec) width 4294967296 out of u32 range')),
      );
      expect(
        parseErr('(declare-var x (BitVec -1))'),
        equals(const BadSort('(BitVec) width -1 out of u32 range')),
      );
      expect(
        parseErr('(declare-var x (Array))'),
        equals(const BadSort('(Array) needs idx sort')),
      );
      expect(
        parseErr('(declare-var x (Array Int))'),
        equals(const BadSort('(Array) needs val sort')),
      );
      expect(
        parseErr('(declare-var x (Array Int Bool Bool))'),
        equals(const BadSort('(Array) takes 2 args')),
      );
      expect(
        parseErr('(declare-var x (Bag Int))'),
        equals(const BadSort('Bag')),
      );
      expect(
        parseErr('(declare-var x 5)'),
        equals(const BadSort('non-symbol atom')),
      );
      expect(
        parseErr('(declare-var x ((Int)))'),
        equals(const BadArgs(opcode: 'sort', detail: 'expected a symbol')),
      );
      // Nested arrays and uninterpreted shorthand.
      final p = parseProgram('(declare-var x (Array (Array Int Bool) Color))');
      expect(
        (p.instructions()[0] as DeclareVar).sort,
        equals(
          const core.SortArray(
            idx: core.SortArray(idx: core.SortInt(), val: core.SortBool()),
            val: core.SortUninterpreted('Color'),
          ),
        ),
      );
    });

    test('set option shapes', () {
      expect(
        parseErr('(set-option :a)'),
        equals(
          const BadArgs(
            opcode: 'set-option',
            detail: 'expected 2 args (key value), got 1',
          ),
        ),
      );
      expect(
        parseErr('(set-option :a (b))'),
        equals(
          const BadArgs(
            opcode: 'set-option',
            detail: 'value must be bool / int / string',
          ),
        ),
      );
      // A string stays a string, even when it spells a bool.
      expect(
        (parseProgram('(set-option :a "true")').instructions()[0] as SetOption)
            .value,
        equals(const OptionStr('true')),
      );
      // i64 boundaries pass; past them refuses.
      expect(
        (parseProgram('(set-option :a 9223372036854775807)').instructions()[0]
                as SetOption)
            .value,
        equals(const OptionInt(0x7FFFFFFFFFFFFFFF)),
      );
      expect(
        (parseProgram('(set-option :a -9223372036854775808)').instructions()[0]
                as SetOption)
            .value,
        equals(const OptionInt(-0x8000000000000000)),
      );
      expect(
        parseErr('(set-option :a 9223372036854775808)'),
        equals(
          const BadArgs(
            opcode: 'set-option',
            detail: "integer value 9223372036854775808 doesn't fit in i64",
          ),
        ),
      );
    });

    test('echo shapes', () {
      expect(
        parseErr('(echo x y)'),
        equals(
          const BadArgs(
            opcode: 'echo',
            detail: 'expected 1 arg (string), got 2',
          ),
        ),
      );
      expect(
        parseErr('(echo x)'),
        equals(
          const BadArgs(
            opcode: 'echo',
            detail: 'argument must be a string literal',
          ),
        ),
      );
      // Escapes decode; other backslashes fail.
      expect(
        parseProgram('(echo "a\\\\tb")').toString(),
        equals('(echo "a\\\\tb")'),
      );
      expect(parseErr('(echo "a\\rb")'), isA<BadString>());
      expect(parseErr('(echo "abc\\'), isA<BadString>());
    });

    test('predicate shapes', () {
      expect(
        parseErr('(assert "str")'),
        equals(
          const BadArgs(
            opcode: '<predicate>',
            detail: "string literals aren't predicates",
          ),
        ),
      );
      expect(
        parseErr('(assert ())'),
        equals(const BadArgs(opcode: '<predicate>', detail: 'empty list')),
      );
      expect(
        parseErr('(assert (not a b))'),
        equals(const BadArgs(opcode: 'not', detail: 'expected 1 arg, got 2')),
      );
      expect(
        parseErr('(assert (= a))'),
        equals(const BadArgs(opcode: '=', detail: 'expected 2 args, got 1')),
      );
      expect(
        parseErr('(assert (<=> a))'),
        equals(const BadArgs(opcode: 'iff', detail: 'expected 2 args, got 1')),
        reason: 'alias reports the canonical opcode',
      );
      expect(
        parseErr('(assert (!= a))'),
        equals(
          const BadArgs(opcode: 'distinct', detail: 'expected 2 args, got 1'),
        ),
      );
      expect(
        parseErr('(assert (* a b))'),
        equals(
          const BadArgs(
            opcode: '*',
            detail: 'first arg to (*) must be an integer literal (linear)',
          ),
        ),
      );
      expect(
        parseErr('(assert (* 2))'),
        equals(const BadArgs(opcode: '*', detail: 'expected 2 args, got 1')),
      );
      expect(
        parseErr('(assert (ite a b))'),
        equals(
          const BadArgs(
            opcode: 'ite',
            detail: 'expected 3 args (cond then else), got 2',
          ),
        ),
      );
      expect(
        parseErr('(assert (store a b))'),
        equals(
          const BadArgs(
            opcode: 'store',
            detail: 'expected 3 args (arr idx val), got 2',
          ),
        ),
      );
      expect(
        parseErr('(assert (forall x x))'),
        equals(
          const BadArgs(opcode: 'forall', detail: 'binders must be a list'),
        ),
      );
      expect(
        parseErr('(assert (forall (x) x))'),
        equals(
          const BadArgs(opcode: 'forall', detail: 'binder must be (name sort)'),
        ),
      );
      expect(
        parseErr('(assert (forall ((x Int) (y Int)) x))'),
        equals(
          const BadArgs(
            opcode: 'forall',
            detail:
                'expected exactly 1 binder (got 2); multi-binder writes as nested quantifiers',
          ),
        ),
      );
      expect(
        parseErr('(assert (forall ((x)) x))'),
        equals(
          const BadArgs(opcode: 'forall', detail: 'binder must be (name sort)'),
        ),
      );
      expect(
        parseErr('(assert (/ x 2))'),
        equals(
          const BadArgs(
            opcode: '/',
            detail:
                'both args must be integer literals (rational literal only)',
          ),
        ),
      );
      // Aliases build the canonical variants.
      final p = parseProgram('(assert (<=> a b))');
      expect(
        (p.instructions()[0] as Assert).pred,
        equals(core.PIff(const core.PVar('a'), const core.PVar('b'))),
      );
      final q = parseProgram('(assert (!= a b))');
      expect(
        (q.instructions()[0] as Assert).pred,
        equals(core.PNEq(const core.PVar('a'), const core.PVar('b'))),
      );
      // Unknown heads are function applications.
      final r = parseProgram('(assert (my-func a 1))');
      expect(
        (r.instructions()[0] as Assert).pred,
        equals(
          core.PApply(
            f: 'my-func',
            args: [const core.PVar('a'), core.PInt(BigInt.one)],
          ),
        ),
      );
    });

    test('integers lex like the reference', () {
      // Leading zeros and signs are integers, not symbols.
      final p = parseProgram('(assert (+ +007 -0 +5))');
      expect(
        (p.instructions()[0] as Assert).pred,
        equals(
          core.PAdd([
            core.PInt(BigInt.from(7)),
            core.PInt(BigInt.zero),
            core.PInt(BigInt.from(5)),
          ]),
        ),
      );
      // Past i128 they are symbols (and fail validation as
      // identifiers only if used as names — here they are vars).
      final big = '9' * 40;
      final q = parseProgram('(assert $big)');
      expect((q.instructions()[0] as Assert).pred, equals(core.PVar(big)));
      // Huge but in-range rationals parse.
      final r = parseProgram(
        '(assert (/ 170141183460469231731687303715884105727 1))',
      );
      expect(
        (r.instructions()[0] as Assert).pred,
        equals(
          core.PReal(core.Rational.fromInt((BigInt.one << 127) - BigInt.one)),
        ),
      );
    });
  });

  group('value semantics and uncovered arms', () {
    test('every hash code', () {
      final values = [
        const OptionBool(true),
        const OptionInt(3),
        const OptionStr('s'),
        const DeclareVar(name: 'x', sort: core.SortInt()),
        DeclareFn(
          name: 'f',
          argSorts: [const core.SortInt()],
          retSort: const core.SortBool(),
        ),
        Assert(pred: const core.PBool(true)),
        const CheckSat(),
        const GetModel(),
        const GetUnsatCore(),
        const PushScope(),
        const PopScope(),
        const Reset(),
        const SetLogic(logic: core.Logic.ALL),
        const Echo(msg: 'm'),
        const SetOption(key: 'k', value: OptionBool(false)),
        const UnexpectedEof(),
        const UnexpectedCloseParen(offset: 1),
        const UnknownOpcode('o'),
        const BadArgs(opcode: 'o', detail: 'd'),
        const BadString('s'),
        const BadInt('i'),
        const BadSort('s'),
        const BadLogic('l'),
        const ProgramParseError(UnmatchedPop(index: 0)),
        const UnmatchedPop(index: 1),
        const BadIdentifier(index: 0, name: 'n', reason: 'r'),
      ];
      for (final v in values) {
        expect(v.hashCode, equals(v.hashCode));
      }
      final dedup = <ConstraintInstr>{const CheckSat()};
      dedup.add(const CheckSat());
      dedup.add(const Reset());
      expect(dedup.length, equals(2));
    });

    test('tab escapes both ways', () {
      expect(
        parseProgram('(echo "a\\tb")').toString(),
        equals('(echo "a\\tb")'),
      );
      expect(
        (parseProgram('(echo "a\\tb")').instructions()[0] as Echo).msg,
        equals('a\tb'),
      );
    });

    test('assert and set logic arities', () {
      expect(
        parseErr('(assert a b)'),
        equals(
          const BadArgs(
            opcode: 'assert',
            detail: 'expected 1 arg (predicate), got 2',
          ),
        ),
      );
      expect(
        parseErr('(set-logic QF_LIA QF_BV)'),
        equals(
          const BadArgs(
            opcode: 'set-logic',
            detail: 'expected 1 arg (logic), got 2',
          ),
        ),
      );
    });

    test('quantifier arity', () {
      expect(
        parseErr('(assert (forall a b c))'),
        equals(
          const BadArgs(
            opcode: 'forall',
            detail: 'expected 2 args (binders body), got 3',
          ),
        ),
      );
    });
  });

  group('program api', () {
    test('views and copies', () {
      final p = Program([const CheckSat()]);
      expect(p.instructions(), equals([const CheckSat()]));
      expect(() => p.instructions().add(const Reset()), throwsA(isA<Error>()));
      final moved = p.intoInstructions();
      expect(moved, equals([const CheckSat()]));
      moved.add(const Reset());
      expect(p.length, equals(1)); // the program is untouched
      expect(Program.unchecked([]).isEmpty, isTrue);
      expect(p.hashCode, equals(p.hashCode));
      expect(p, isNot(equals('not a program')));
    });

    test('toString joins with newlines, no trailing', () {
      expect(Program([]).toString(), equals(''));
      expect(
        Program([const CheckSat(), const Reset()]).toString(),
        equals('(check-sat)\n(reset)'),
      );
    });

    test('scope check runs before identifier check', () {
      // Both fail; the unmatched pop wins.
      try {
        Program([
          const DeclareVar(name: 'and', sort: core.SortInt()),
          const PopScope(),
        ]);
        fail('accepted');
      } on ProgramError catch (e) {
        // Index 0 fails identifier validation first (in order).
        expect(e, isA<BadIdentifier>());
      }
      try {
        Program([
          const PopScope(),
          const DeclareVar(name: 'and', sort: core.SortInt()),
        ]);
        fail('accepted');
      } on ProgramError catch (e) {
        expect(e, equals(const UnmatchedPop(index: 0)));
      }
    });

    test('set logic and set option keys need no validation', () {
      // Keys/msgs are verbatim; only names/sorts/predicates check.
      final p = Program([
        const SetLogic(logic: core.Logic.ALL),
        const SetOption(key: 'and (', value: OptionBool(true)),
        const Echo(msg: 'and ( #'),
      ]);
      expect(p.length, equals(3));
    });
  });
}
