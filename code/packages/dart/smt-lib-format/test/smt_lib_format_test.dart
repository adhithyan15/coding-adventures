/// Mirrors of the reference `smt-lib-format` test suite (46 tests).
///
/// Two reference tests feed invalid UTF-8 byte strings through
/// `from_utf8_unchecked`; that input is unrepresentable in Dart's
/// `String`, so they are skipped with notes.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart'
    as ins;
import 'package:coding_adventures_smt_lib_format/smt_lib_format.dart';
import 'package:test/test.dart';

final _minI128 = -(BigInt.one << 127);

void _assertRoundTrip(ins.Program p) {
  final text = write(p);
  final parsed = read(text);
  expect(parsed, equals(p), reason: 'round-trip mismatch.\nText was:\n$text');
}

ins.Assert _assert(core.Predicate pred) => ins.Assert(pred: pred);

void main() {
  group('single-command round-trips', () {
    test('round trip check sat', () {
      final p = ins.Program([const ins.CheckSat()]);
      _assertRoundTrip(p);
    });

    test('round trip get model unsat core reset', () {
      final p = ins.Program([
        const ins.GetModel(),
        const ins.GetUnsatCore(),
        const ins.Reset(),
      ]);
      _assertRoundTrip(p);
    });

    test('round trip set logic all variants', () {
      final p = ins.Program([
        const ins.SetLogic(logic: core.Logic.QF_Bool),
        const ins.SetLogic(logic: core.Logic.QF_LIA),
        const ins.SetLogic(logic: core.Logic.QF_LRA),
        const ins.SetLogic(logic: core.Logic.QF_BV),
        const ins.SetLogic(logic: core.Logic.QF_AUFLIA),
        const ins.SetLogic(logic: core.Logic.LIA),
        const ins.SetLogic(logic: core.Logic.ALL),
      ]);
      _assertRoundTrip(p);
    });

    test('round trip declare const all sorts', () {
      final p = ins.Program([
        const ins.DeclareVar(name: 'b', sort: core.SortBool()),
        const ins.DeclareVar(name: 'i', sort: core.SortInt()),
        const ins.DeclareVar(name: 'r', sort: core.SortReal()),
        const ins.DeclareVar(name: 'v', sort: core.SortBitVec(32)),
        const ins.DeclareVar(
            name: 'a',
            sort: core.SortArray(idx: core.SortInt(), val: core.SortBool())),
        const ins.DeclareVar(name: 'u', sort: core.SortUninterpreted('Color')),
      ]);
      _assertRoundTrip(p);
    });

    test('round trip declare fun', () {
      final p = ins.Program([
        ins.DeclareFn(
            name: 'len',
            argSorts: [const core.SortInt(), const core.SortBool()],
            retSort: const core.SortInt()),
        // A nullary declare-fun is the long form of declare-const;
        // the writer always emits the short form, so round-trip
        // canonicalises here.
        const ins.DeclareVar(name: 'nullary', sort: core.SortBool()),
      ]);
      _assertRoundTrip(p);
    });

    test('round trip push pop', () {
      final p = ins.Program([
        const ins.PushScope(),
        const ins.PushScope(),
        const ins.PopScope(),
        const ins.PopScope(),
      ]);
      _assertRoundTrip(p);
    });

    test('round trip echo with unicode', () {
      final p = ins.Program([
        const ins.Echo(msg: 'hello'),
        const ins.Echo(msg: 'with "quotes" and \\ slash'),
        const ins.Echo(msg: 'héllo 世界 🦀'),
      ]);
      _assertRoundTrip(p);
    });

    test('round trip set option all value kinds', () {
      final p = ins.Program([
        const ins.SetOption(
            key: ':produce-models', value: ins.OptionBool(true)),
        const ins.SetOption(key: ':random-seed', value: ins.OptionInt(-7)),
        const ins.SetOption(key: ':status', value: ins.OptionStr('unsat')),
      ]);
      _assertRoundTrip(p);
    });
  });

  group('predicate round-trips', () {
    test('round trip assert bool lit', () {
      final p = ins.Program(
          [_assert(const core.PBool(true)), _assert(const core.PBool(false))]);
      _assertRoundTrip(p);
    });

    test('round trip assert var int', () {
      final p = ins.Program([
        _assert(core.PVar('x')),
        _assert(core.PInt(BigInt.from(42))),
        _assert(core.PInt(BigInt.from(-100))),
      ]);
      _assertRoundTrip(p);
    });

    test('round trip assert real literal', () {
      final p = ins.Program([
        _assert(core.PReal(core.Rational.of(BigInt.from(3), BigInt.from(4)))),
        _assert(core.PReal(core.Rational.of(BigInt.from(-5), BigInt.from(7)))),
        // Integer rational round-trips as a decimal literal.
        _assert(core.PReal(core.Rational.of(BigInt.from(2), BigInt.one))),
        _assert(core.PReal(core.Rational.of(BigInt.from(-3), BigInt.one))),
      ]);
      _assertRoundTrip(p);
    });

    test('round trip assert apply', () {
      final p = ins.Program([
        _assert(core.PApply(
            f: 'len', args: [core.PVar('xs'), core.PInt(BigInt.zero)]))
      ]);
      _assertRoundTrip(p);
    });

    test('round trip assert boolean combinators', () {
      final x = core.PVar('x');
      final y = core.PVar('y');
      final p = ins.Program([
        _assert(core.PAnd([x, y])),
        _assert(core.POr([x, y])),
        _assert(core.PNot(x)),
        _assert(core.PImplies(x, y)),
        // NOTE: Iff round-trips as Eq (SMT-LIB overloads `=`).
        // That divergence is documented; not tested here to avoid
        // the asymmetry breaking the round-trip helper.
        _assert(core.PEq(x, y)),
      ]);
      _assertRoundTrip(p);
    });

    test('round trip assert arithmetic and comparisons', () {
      final x = core.PVar('x');
      final y = core.PVar('y');
      final p = ins.Program([
        _assert(core.PAdd([x, y, core.PInt(BigInt.from(3))])),
        _assert(core.PSub(x, y)),
        _assert(core.PMul(coef: BigInt.from(5), term: x)),
        _assert(core.PMul(coef: BigInt.from(-3), term: x)),
        _assert(core.PEq(x, y)),
        _assert(core.PNEq(x, y)),
        _assert(core.PLe(x, y)),
        _assert(core.PLt(x, y)),
        _assert(core.PGe(x, y)),
        _assert(core.PGt(x, y)),
      ]);
      _assertRoundTrip(p);
    });

    test('round trip assert ite', () {
      final p = ins.Program([
        _assert(core.PIte(
            core.PVar('c'), core.PInt(BigInt.one), core.PInt(BigInt.zero)))
      ]);
      _assertRoundTrip(p);
    });

    test('round trip assert quantifiers', () {
      final p = ins.Program([
        _assert(core.PForall(
            variable: 'x',
            sort: const core.SortInt(),
            body: core.PGe(core.PVar('x'), core.PInt(BigInt.zero)))),
        _assert(core.PExists(
            variable: 'y', sort: const core.SortBool(), body: core.PVar('y'))),
      ]);
      _assertRoundTrip(p);
    });

    test('round trip assert arrays', () {
      final p = ins.Program([
        _assert(core.PSelect(arr: core.PVar('a'), idx: core.PInt(BigInt.zero))),
        _assert(core.PStore(
            arr: core.PVar('a'),
            idx: core.PInt(BigInt.one),
            val: const core.PBool(true))),
      ]);
      _assertRoundTrip(p);
    });
  });

  group('realistic programs', () {
    test('round trip realistic qf lia program', () {
      final p = ins.Program([
        const ins.SetLogic(logic: core.Logic.QF_LIA),
        const ins.SetOption(
            key: ':produce-models', value: ins.OptionBool(true)),
        const ins.DeclareVar(name: 'x', sort: core.SortInt()),
        const ins.DeclareVar(name: 'y', sort: core.SortInt()),
        _assert(core.PGe(core.PVar('x'), core.PInt(BigInt.zero))),
        _assert(core.PLe(core.PAdd([core.PVar('x'), core.PVar('y')]),
            core.PInt(BigInt.from(100)))),
        const ins.PushScope(),
        _assert(core.PGe(core.PVar('y'), core.PInt(BigInt.from(50)))),
        const ins.CheckSat(),
        const ins.GetModel(),
        const ins.PopScope(),
        const ins.CheckSat(),
      ]);
      _assertRoundTrip(p);
    });
  });

  group('reader-only acceptance', () {
    test('read real world smt2 with set info and exit', () {
      // Mini benchmark in real SMT-LIB style — set-info and exit
      // should be ignored, declare-const accepted, push N expanded.
      const text = '''
            ; Real benchmark from "the wild"
            (set-info :status sat)
            (set-info :smt-lib-version 2.6)
            (set-logic QF_LIA)
            (declare-const x Int)
            (declare-const y Int)
            (assert (>= x 0))
            (assert (>= y 0))
            (assert (= (+ x y) 10))
            (push 2)
            (assert (>= x 5))
            (check-sat)
            (get-model)
            (pop 2)
            (check-sat)
            (exit)
        ''';
      final p = read(text);
      // 1 set-logic + 2 declare + 3 assert + 2 push + 1 assert + 1 check-sat
      // + 1 get-model + 2 pop + 1 check-sat = 14 instrs.
      expect(p.instructions().length, equals(14));
      // First instruction is the set-logic (set-info dropped).
      expect(p.instructions()[0],
          equals(const ins.SetLogic(logic: core.Logic.QF_LIA)));
    });

    test('read declare fun long form short canonicalises', () {
      final p = read('(declare-fun x () Int)');
      expect(p.instructions(),
          equals([const ins.DeclareVar(name: 'x', sort: core.SortInt())]));
    });

    test('read iff overloads to eq', () {
      // SMT-LIB has no `iff`; `=` does double duty for Eq + Iff.
      final p = read('(assert (= true false))');
      expect(p.instructions()[0], isA<ins.Assert>());
      expect((p.instructions()[0] as ins.Assert).pred, isA<core.PEq>());
    });

    test('read unary minus on int literal', () {
      final p = read('(assert (= x (- 7)))');
      final instr = p.instructions()[0];
      expect(instr, isA<ins.Assert>());
      final pred = (instr as ins.Assert).pred;
      expect(pred, isA<core.PEq>());
      expect((pred as core.PEq).b, equals(core.PInt(BigInt.from(-7))));
    });

    test('read decimal literal to rational', () {
      final p = read('(assert (>= x 1.5))');
      final instr = p.instructions()[0];
      expect(instr, isA<ins.Assert>());
      final pred = (instr as ins.Assert).pred;
      expect(pred, isA<core.PGe>());
      expect((pred as core.PGe).b,
          equals(core.PReal(core.Rational.of(BigInt.from(3), BigInt.from(2)))));
    });

    test('read multi binder quantifier lowers to nested', () {
      const text = '(assert (forall ((x Int) (y Int)) (>= (+ x y) 0)))';
      final p = read(text);
      // Nested: forall x. forall y. (>= (+ x y) 0)
      final instr = p.instructions()[0];
      expect(instr, isA<ins.Assert>());
      final pred = (instr as ins.Assert).pred;
      expect(pred, isA<core.PForall>());
      final outer = pred as core.PForall;
      expect(outer.variable, equals('x'));
      expect(outer.body, isA<core.PForall>());
    });

    test('read indexed bitvec sort', () {
      final p = read('(declare-const v (_ BitVec 32))');
      expect(p.instructions()[0],
          equals(const ins.DeclareVar(name: 'v', sort: core.SortBitVec(32))));
    });

    test('read array sort', () {
      final p = read('(declare-const a (Array Int Bool))');
      final instr = p.instructions()[0];
      expect(instr, isA<ins.DeclareVar>());
      expect(
          (instr as ins.DeclareVar).sort,
          equals(
              const core.SortArray(idx: core.SortInt(), val: core.SortBool())));
    });

    test('read smt lib double quote escape', () {
      // SMT-LIB v2.6 string literals: `""` is an embedded double-quote.
      final p = read('(echo "hello ""world""")');
      expect(p.instructions()[0], equals(const ins.Echo(msg: 'hello "world"')));
    });

    test('read set option with keyword', () {
      final p = read('(set-option :produce-models true)');
      expect(
          p.instructions()[0],
          equals(const ins.SetOption(
              key: ':produce-models', value: ins.OptionBool(true))));
    });
  });

  group('error cases', () {
    test('unknown command errors', () {
      expect(() => read('(do-magic)'),
          throwsA(equals(const SmtLibUnknownCommand('do-magic'))));
    });

    test('unknown logic errors', () {
      expect(() => read('(set-logic UNKNOWN)'),
          throwsA(equals(const SmtLibBadLogic('UNKNOWN'))));
    });

    test('unmatched close paren errors', () {
      expect(() => read('(check-sat))'),
          throwsA(isA<SmtLibUnexpectedCloseParen>()));
    });

    test('unmatched open paren errors', () {
      expect(() => read('(check-sat'),
          throwsA(equals(const SmtLibUnexpectedEof())));
    });

    test('unterminated string errors', () {
      expect(() => read('(echo "hello'), throwsA(isA<SmtLibBadString>()));
    });

    test('invalid utf8 in string errors',
        skip: 'input is unrepresentable: '
            'the reference feeds invalid UTF-8 bytes through '
            'from_utf8_unchecked, but Dart String is always valid Unicode', () {
      expect(true, isFalse, reason: 'unrepresentable input (see skip note)');
    });

    test('validation error propagates', () {
      expect(() => read('(pop)'), throwsA(isA<SmtLibProgram>()));
    });

    test('push pop count overflow errors', () {
      expect(
          () => read('(push 99999)'),
          throwsA(isA<SmtLibBadCommand>()
              .having((e) => e.command, 'command', equals('push'))));
    });

    test('bad decimal overflow errors', () {
      // 39 nines after the decimal point — 10^39 doesn't fit in i128 (max ~10^38).
      expect(
          () =>
              read('(assert (>= x 1.999999999999999999999999999999999999999))'),
          throwsA(isA<SmtLibBadInt>()));
    });

    test('smt lib error displays', () {
      expect(const SmtLibUnexpectedEof().toString(),
          equals('unexpected end of input'));
      expect(const SmtLibUnknownCommand('foo').toString(),
          equals('unknown command `foo`'));
      expect(const SmtLibTooDeep(depth: 1025, max: 1024).toString(),
          equals('parenthesis nesting depth 1025 exceeds cap 1024'));
    });
  });

  group('security-review hardening', () {
    test('unary minus on i128 min errors not panics', () {
      // The inner `-N` parses as an i128::MIN int token directly;
      // the outer `(- ...)` then attempts to negate that, which
      // overflows. Must surface as BadInt, not throw.
      final text = '(assert (= x (- $_minI128)))';
      expect(() => read(text), throwsA(isA<SmtLibBadInt>()));
    });

    test('star coef negation on i128 min errors not panics', () {
      // (* (- N) x) where N == i128::MIN → coef = -N = overflow.
      final text = '(assert (= y (* (- $_minI128) x)))';
      expect(() => read(text), throwsA(isA<SmtLibBadTerm>()));
    });

    test('rational division by zero errors not panics', () {
      expect(
          () => read('(assert (>= x (/ 3 0)))'),
          throwsA(isA<SmtLibBadTerm>()
              .having((e) => e.message, 'message', contains('zero'))));
    });

    test('rational with i128 min operand errors not panics', () {
      final text = '(assert (>= x (/ $_minI128 1)))';
      expect(() => read(text), throwsA(isA<SmtLibBadTerm>()));
    });

    test('parser depth cap fires', () {
      // (assert (and (and (and (and true)))))
      // Depth: assert=1, and=2, and=3, and=4, and=5. Cap 4 → reject.
      const nested = '(assert (and (and (and (and true)))))';
      expect(() => readWithLimit(nested, 4),
          throwsA(equals(const SmtLibTooDeep(depth: 5, max: 4))));
    });

    test('parser depth cap default accepts normal input', () {
      // The default cap (1024) is generous; a 30-deep expression is
      // well within real-world SMT-LIB benchmark norms.
      final s = StringBuffer();
      for (var i = 0; i < 30; i++) {
        s.write('(');
        s.write('and ');
      }
      s.write('true');
      for (var i = 0; i < 30; i++) {
        s.write(')');
      }
      final asserted = '(assert ${s.toString()})';
      // Should parse without TooDeep.
      expect(() => read(asserted), returnsNormally);
    });

    test('read with limit overrides cap', () {
      // (assert (and (and (and true))))
      // Depth: assert=1, and=2, and=3, and=4.
      const nested = '(assert (and (and (and true))))';
      expect(() => readWithLimit(nested, 4), returnsNormally);
      expect(() => readWithLimit(nested, 3), throwsA(isA<SmtLibTooDeep>()));
    });

    test('invalid utf8 in atom errors',
        skip: 'input is unrepresentable: '
            'the reference feeds invalid UTF-8 bytes through '
            'from_utf8_unchecked, but Dart String is always valid Unicode', () {
      expect(true, isFalse, reason: 'unrepresentable input (see skip note)');
    });
  });
}
