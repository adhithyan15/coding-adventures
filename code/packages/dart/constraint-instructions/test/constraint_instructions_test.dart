/// Port of the reference `constraint-instructions` suite (56
/// tests).
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart';
import 'package:test/test.dart';

void roundTrip(Program p) {
  final text = p.toString();
  final parsed = parseProgram(text);
  expect(parsed, equals(p), reason: 'round-trip mismatch.\nText was:\n$text');
}

ConstraintInstr assertInstr(core.Predicate pred) => Assert(pred: pred);

void main() {
  group('display', () {
    test('check sat', () {
      expect(const CheckSat().toString(), equals('(check-sat)'));
    });

    test('declare var', () {
      const i = DeclareVar(name: 'x', sort: core.SortInt());
      expect(i.toString(), equals('(declare-var x Int)'));
    });

    test('declare fn', () {
      final i = DeclareFn(
        name: 'f',
        argSorts: [const core.SortInt(), const core.SortBool()],
        retSort: const core.SortInt(),
      );
      expect(i.toString(), equals('(declare-fn f (Int Bool) Int)'));
    });

    test('set logic', () {
      const i = SetLogic(logic: core.Logic.QF_LIA);
      expect(i.toString(), equals('(set-logic QF_LIA)'));
    });

    test('echo escapes', () {
      const i = Echo(msg: 'hello "world"\n');
      expect(i.toString(), equals('(echo "hello \\"world\\"\\n")'));
    });

    test('set option bool int str', () {
      const a = SetOption(key: ':produce-models', value: OptionBool(true));
      expect(a.toString(), equals('(set-option :produce-models true)'));
      const b = SetOption(key: ':random-seed', value: OptionInt(42));
      expect(b.toString(), equals('(set-option :random-seed 42)'));
      const c = SetOption(key: ':status', value: OptionStr('sat'));
      expect(c.toString(), equals('(set-option :status "sat")'));
    });
  });

  group('mnemonic', () {
    test('covers all opcodes', () {
      final xs = [
        const DeclareVar(name: 'x', sort: core.SortInt()).mnemonic(),
        DeclareFn(
          name: 'f',
          argSorts: [],
          retSort: const core.SortBool(),
        ).mnemonic(),
        Assert(pred: const core.PBool(true)).mnemonic(),
        const CheckSat().mnemonic(),
        const GetModel().mnemonic(),
        const GetUnsatCore().mnemonic(),
        const PushScope().mnemonic(),
        const PopScope().mnemonic(),
        const Reset().mnemonic(),
        const SetLogic(logic: core.Logic.QF_LIA).mnemonic(),
        const Echo(msg: 'x').mnemonic(),
        const SetOption(key: 'k', value: OptionBool(true)).mnemonic(),
      ];
      // All twelve are distinct.
      expect(xs.toSet().length, equals(12));
    });
  });

  group('program validation', () {
    test('empty program validates', () {
      final p = Program([]);
      expect(p.length, equals(0));
      expect(p.isEmpty, isTrue);
    });

    test('balanced push pop validates', () {
      final p = Program([
        const PushScope(),
        const PushScope(),
        const PopScope(),
        const PopScope(),
      ]);
      expect(p.length, equals(4));
    });

    test('trailing unmatched push is allowed', () {
      // Only unmatched *pops* are an error.
      final p = Program([const PushScope()]);
      expect(p.length, equals(1));
    });

    test('unmatched pop is rejected', () {
      try {
        Program([const PopScope()]);
        fail('accepted unmatched pop');
      } on ProgramError catch (e) {
        expect(e, equals(const UnmatchedPop(index: 0)));
      }
    });

    test('pop after reset is rejected', () {
      // After (reset) the scope stack is cleared.
      try {
        Program([const PushScope(), const Reset(), const PopScope()]);
        fail('accepted pop after reset');
      } on ProgramError catch (e) {
        expect(e, equals(const UnmatchedPop(index: 2)));
      }
    });

    test('new unchecked skips validation', () {
      final p = Program.unchecked([const PopScope()]);
      expect(p.length, equals(1));
    });
  });

  group('round trip opcodes', () {
    test('check sat', () {
      roundTrip(Program([const CheckSat()]));
    });

    test('get model unsat core reset', () {
      roundTrip(
        Program([const GetModel(), const GetUnsatCore(), const Reset()]),
      );
    });

    test('declare var all sorts', () {
      roundTrip(
        Program([
          const DeclareVar(name: 'b', sort: core.SortBool()),
          const DeclareVar(name: 'i', sort: core.SortInt()),
          const DeclareVar(name: 'r', sort: core.SortReal()),
          const DeclareVar(name: 'v', sort: core.SortBitVec(32)),
          const DeclareVar(
            name: 'a',
            sort: core.SortArray(idx: core.SortInt(), val: core.SortBool()),
          ),
          const DeclareVar(name: 'u', sort: core.SortUninterpreted('Color')),
        ]),
      );
    });

    test('declare fn', () {
      roundTrip(
        Program([
          DeclareFn(
            name: 'len',
            argSorts: [const core.SortInt(), const core.SortBool()],
            retSort: const core.SortInt(),
          ),
          DeclareFn(
            name: 'nullary',
            argSorts: [],
            retSort: const core.SortBool(),
          ),
        ]),
      );
    });

    test('set logic all variants', () {
      roundTrip(
        Program([
          const SetLogic(logic: core.Logic.QF_Bool),
          const SetLogic(logic: core.Logic.QF_LIA),
          const SetLogic(logic: core.Logic.QF_LRA),
          const SetLogic(logic: core.Logic.QF_BV),
          const SetLogic(logic: core.Logic.QF_AUFLIA),
          const SetLogic(logic: core.Logic.LIA),
          const SetLogic(logic: core.Logic.ALL),
        ]),
      );
    });

    test('push pop', () {
      roundTrip(Program([const PushScope(), const PopScope()]));
    });

    test('echo with escapes', () {
      roundTrip(
        Program([
          const Echo(msg: 'hello'),
          const Echo(msg: 'with "quotes" and \\ slash and newline\nhere'),
        ]),
      );
    });

    test('set option all value kinds', () {
      roundTrip(
        Program([
          const SetOption(key: ':produce-models', value: OptionBool(true)),
          const SetOption(key: ':random-seed', value: OptionInt(-7)),
          const SetOption(key: ':status', value: OptionStr('unsat')),
        ]),
      );
    });
  });

  group('round trip predicates', () {
    test('bool lit', () {
      roundTrip(
        Program([
          assertInstr(const core.PBool(true)),
          assertInstr(const core.PBool(false)),
        ]),
      );
    });

    test('var int', () {
      roundTrip(
        Program([
          assertInstr(const core.PVar('x')),
          assertInstr(core.PInt(BigInt.from(42))),
          assertInstr(core.PInt(BigInt.from(-100))),
        ]),
      );
    });

    test('real literal', () {
      roundTrip(
        Program([
          assertInstr(
            core.PReal(core.Rational.of(BigInt.from(3), BigInt.from(4))),
          ),
        ]),
      );
    });

    test('apply', () {
      roundTrip(
        Program([
          assertInstr(
            core.PApply(
              f: 'len',
              args: [const core.PVar('xs'), core.PInt(BigInt.zero)],
            ),
          ),
        ]),
      );
    });

    test('boolean combinators', () {
      const x = core.PVar('x');
      const y = core.PVar('y');
      roundTrip(
        Program([
          assertInstr(core.PAnd([x, y])),
          assertInstr(core.POr([x, y])),
          assertInstr(core.PNot(x)),
          assertInstr(core.PImplies(x, y)),
          assertInstr(core.PIff(x, y)),
        ]),
      );
    });

    test('arithmetic and comparisons', () {
      const x = core.PVar('x');
      const y = core.PVar('y');
      roundTrip(
        Program([
          assertInstr(core.PAdd([x, y, core.PInt(BigInt.from(3))])),
          assertInstr(core.PSub(x, y)),
          assertInstr(core.PMul(coef: BigInt.from(5), term: x)),
          assertInstr(core.PEq(x, y)),
          assertInstr(core.PNEq(x, y)),
          assertInstr(core.PLe(x, y)),
          assertInstr(core.PLt(x, y)),
          assertInstr(core.PGe(x, y)),
          assertInstr(core.PGt(x, y)),
        ]),
      );
    });

    test('ite', () {
      roundTrip(
        Program([
          assertInstr(
            core.PIte(
              const core.PVar('c'),
              core.PInt(BigInt.one),
              core.PInt(BigInt.zero),
            ),
          ),
        ]),
      );
    });

    test('quantifiers', () {
      roundTrip(
        Program([
          assertInstr(
            core.PForall(
              variable: 'x',
              sort: const core.SortInt(),
              body: core.PGe(const core.PVar('x'), core.PInt(BigInt.zero)),
            ),
          ),
          assertInstr(
            core.PExists(
              variable: 'y',
              sort: const core.SortBool(),
              body: const core.PVar('y'),
            ),
          ),
        ]),
      );
    });

    test('arrays', () {
      roundTrip(
        Program([
          assertInstr(
            core.PSelect(
              arr: const core.PVar('a'),
              idx: core.PInt(BigInt.zero),
            ),
          ),
          assertInstr(
            core.PStore(
              arr: const core.PVar('a'),
              idx: core.PInt(BigInt.one),
              val: const core.PBool(true),
            ),
          ),
        ]),
      );
    });
  });

  group('round trip realistic', () {
    test('qf lia program', () {
      final p = Program([
        const SetLogic(logic: core.Logic.QF_LIA),
        const SetOption(key: ':produce-models', value: OptionBool(true)),
        const DeclareVar(name: 'x', sort: core.SortInt()),
        const DeclareVar(name: 'y', sort: core.SortInt()),
        assertInstr(core.PGe(const core.PVar('x'), core.PInt(BigInt.zero))),
        assertInstr(
          core.PLe(
            core.PAdd([const core.PVar('x'), const core.PVar('y')]),
            core.PInt(BigInt.from(100)),
          ),
        ),
        const PushScope(),
        assertInstr(core.PGe(const core.PVar('y'), core.PInt(BigInt.from(50)))),
        const CheckSat(),
        const GetModel(),
        const PopScope(),
        const CheckSat(),
      ]);
      roundTrip(p);
    });
  });

  group('parser edge cases', () {
    test('skips comments and whitespace', () {
      const text =
          '; opening comment\n'
          '(set-logic QF_LIA) ; inline comment\n'
          '(declare-var x Int)\n'
          '; another comment\n'
          '\n'
          '(assert (>= x 0))\n'
          '(check-sat)\n';
      final p = parseProgram(text);
      expect(p.length, equals(4));
    });

    test('unknown opcode', () {
      try {
        parseProgram('(do-magic)');
        fail('accepted unknown opcode');
      } on ParseError catch (e) {
        expect(e, equals(const UnknownOpcode('do-magic')));
      }
    });

    test('unknown logic', () {
      try {
        parseProgram('(set-logic UNKNOWN)');
        fail('accepted unknown logic');
      } on ParseError catch (e) {
        expect(e, equals(const BadLogic('UNKNOWN')));
      }
    });

    test('bad arity', () {
      try {
        parseProgram('(check-sat oops)');
        fail('accepted bad arity');
      } on ParseError catch (e) {
        expect(e is BadArgs && e.opcode == 'check-sat', isTrue);
      }
    });

    test('unmatched close paren', () {
      try {
        parseProgram('(check-sat))');
        fail('accepted unmatched paren');
      } on ParseError catch (e) {
        expect(e, isA<UnexpectedCloseParen>());
      }
    });

    test('unmatched open paren', () {
      try {
        parseProgram('(check-sat');
        fail('accepted unmatched paren');
      } on ParseError catch (e) {
        expect(e, equals(const UnexpectedEof()));
      }
    });

    test('unterminated string', () {
      try {
        parseProgram('(echo "hello');
        fail('accepted unterminated string');
      } on ParseError catch (e) {
        expect(e, isA<BadString>());
      }
    });

    test('unknown string escape', () {
      try {
        parseProgram('(echo "bad \\q escape")');
        fail('accepted bad escape');
      } on ParseError catch (e) {
        expect(e, isA<BadString>());
      }
    });

    test('validation error propagates', () {
      try {
        parseProgram('(pop)');
        fail('accepted unmatched pop');
      } on ParseError catch (e) {
        expect(e, equals(const ProgramParseError(UnmatchedPop(index: 0))));
      }
    });

    test('int overflow in set option', () {
      // i128::MAX is much bigger than i64::MAX; SetOption rejects
      // it.
      final huge = '(set-option :seed ${(BigInt.one << 127) - BigInt.one})';
      try {
        parseProgram(huge);
        fail('accepted overflowing int');
      } on ParseError catch (e) {
        expect(e is BadArgs && e.opcode == 'set-option', isTrue);
      }
    });
  });

  group('program error display', () {
    test('unmatched pop', () {
      expect(
        const UnmatchedPop(index: 7).toString(),
        equals('unmatched (pop) at instruction index 7'),
      );
    });
  });

  group('identifier validation', () {
    ProgramError programError(ConstraintInstr instr) {
      try {
        Program([instr]);
        fail('accepted bad identifier in $instr');
      } on ProgramError catch (e) {
        return e;
      }
    }

    test('rejects empty identifier', () {
      final err = programError(
        const DeclareVar(name: '', sort: core.SortInt()),
      );
      expect(err is BadIdentifier && err.reason.contains('non-empty'), isTrue);
    });

    test('rejects reserved identifier', () {
      // "and" would re-parse as `PAnd` after round-trip.
      final err = programError(
        const DeclareVar(name: 'and', sort: core.SortInt()),
      );
      expect(err is BadIdentifier && err.reason.contains('reserved'), isTrue);
    });

    test('rejects int lookalike identifier', () {
      final err = programError(
        const DeclareVar(name: '123', sort: core.SortInt()),
      );
      expect(
        err is BadIdentifier && err.reason.contains('integer literal'),
        isTrue,
      );
    });

    test('rejects negative int lookalike identifier', () {
      final err = programError(
        const DeclareVar(name: '-7', sort: core.SortInt()),
      );
      expect(
        err is BadIdentifier && err.reason.contains('integer literal'),
        isTrue,
      );
    });

    test('rejects identifier with whitespace', () {
      final err = programError(
        const DeclareVar(name: 'with space', sort: core.SortInt()),
      );
      expect(err is BadIdentifier && err.reason.contains('delimiter'), isTrue);
    });

    test('rejects identifier with paren', () {
      final err = programError(
        const DeclareVar(name: 'x(y', sort: core.SortInt()),
      );
      expect(err is BadIdentifier && err.reason.contains('delimiter'), isTrue);
    });

    test('rejects var name in predicate', () {
      // Identifier check walks Assert predicates too.
      final err = programError(assertInstr(const core.PVar('forall')));
      expect(err, isA<BadIdentifier>());
    });

    test('rejects apply function name collision', () {
      // Apply{f: "and"} would print as `(and ...)` and re-parse as
      // PAnd.
      final err = programError(
        assertInstr(core.PApply(f: 'and', args: [const core.PVar('x')])),
      );
      expect(err, isA<BadIdentifier>());
    });

    test('rejects quantifier binder collision', () {
      final err = programError(
        assertInstr(
          core.PForall(
            variable: 'true',
            sort: const core.SortBool(),
            body: const core.PBool(true),
          ),
        ),
      );
      expect(err, isA<BadIdentifier>());
    });

    test('rejects uninterpreted sort name collision', () {
      final err = programError(
        const DeclareVar(name: 'x', sort: core.SortUninterpreted('Bool')),
      );
      expect(err, isA<BadIdentifier>());
    });

    test('truncates long identifier in diagnostic', () {
      // Long bad identifier — truncated for the error message.
      final huge = List.filled(200, '(').join();
      final err = programError(
        DeclareVar(name: huge, sort: const core.SortInt()),
      );
      expect(err, isA<BadIdentifier>());
      final name = (err as BadIdentifier).name;
      expect(
        name.runes.length < huge.runes.length,
        isTrue,
        reason: 'should truncate',
      );
      expect(name.endsWith('…'), isTrue, reason: 'should mark truncation');
    });
  });

  group('utf8 in string literals', () {
    test('echo with unicode round trips', () {
      // Multi-byte UTF-8 in Echo / OptionStr must round-trip
      // exactly.
      final p = Program([
        const Echo(msg: 'héllo 世界 🦀'),
        const SetOption(key: ':greeting', value: OptionStr('Olá, mundo')),
      ]);
      roundTrip(p);
    });

    test(
      'rejects invalid utf8 in string',
      () {
        // The reference hand-crafts invalid UTF-8 bytes inside a
        // string literal via unchecked casts. That input is
        // unrepresentable in Dart's String (always valid Unicode),
        // so there is nothing to feed the parser; the BadString
        // invalid-UTF-8 arm exists for the same shape, and its
        // message is pinned by the edge tests.
      },
      skip: 'input unrepresentable in Dart String',
    );
  });

  group('parse error display', () {
    test('displays', () {
      expect(
        const UnexpectedEof().toString(),
        equals('unexpected end of input'),
      );
      expect(
        const UnknownOpcode('foo').toString(),
        equals('unknown opcode `foo`'),
      );
      expect(
        const BadInt('abc').toString(),
        equals('bad integer literal `abc`'),
      );
    });
  });
}
