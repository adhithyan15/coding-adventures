/// Edge cases the reference suite does not pin: value/model
/// corners, dispatch messages, fragment-violation texts, evaluator
/// corners, debug strings, and API details.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart';
import 'package:test/test.dart';

String unknownReason(SolverResult r) {
  if (r is Unknown) {
    return r.reason;
  }
  fail('expected Unknown, got $r');
}

void main() {
  group('value and model corners', () {
    test('value accessors', () {
      expect(const ValueBool(true).asBool(), equals(true));
      expect(const ValueBool(true).asInt(), isNull);
      expect(ValueInt(BigInt.one).asInt(), equals(BigInt.one));
      expect(ValueInt(BigInt.one).asBool(), isNull);
      expect(ValueBitVec(bits: [true, false]).asBvU128(), equals(BigInt.one));
      expect(ValueBitVec(bits: List.filled(129, true)).asBvU128(), isNull,
          reason: 'wider than 128 bits');
      expect(const ValueBool(true).asBvU128(), isNull);
      expect(ValueBitVec(bits: []).asBvU128(), equals(BigInt.zero));
      expect(ValueBitVec(bits: []).toString(), equals('#b'));
      expect(
          ValueBitVec(bits: [true, false, true]).toString(), equals('#b101'));
      expect(ValueBitVec(bits: [true]).toString(), equals('#b1'));
    });

    test('value equality', () {
      expect(const ValueBool(true), isNot(equals(const ValueBool(false))));
      expect(ValueInt(BigInt.one), isNot(equals(ValueInt(BigInt.two))));
      expect(ValueReal(BigInt.one, BigInt.two),
          equals(ValueReal(BigInt.one, BigInt.two)));
      expect(
          ValueBitVec(bits: [true]), isNot(equals(ValueBitVec(bits: [false]))));
      expect(ValueBitVec(bits: [true]),
          isNot(equals(ValueBitVec(bits: [true, true]))));
      expect(const ValueBool(true) == 'x', isFalse);
    });

    test('model iteration and equality', () {
      final m = Model();
      expect(m.isEmpty, isTrue);
      m.insert('b', const ValueBool(true));
      m.insert('x', ValueInt(BigInt.from(3)));
      expect(m.length, equals(2));
      final entries = m.iter().toList();
      expect(entries.length, equals(2));
      final m2 = Model();
      m2.insert('x', ValueInt(BigInt.from(3)));
      m2.insert('b', const ValueBool(true));
      expect(m, equals(m2)); // order-free
      expect(m.hashCode, equals(m2.hashCode));
      m2.insert('y', ValueInt(BigInt.zero));
      expect(m, isNot(equals(m2)));
      expect(m == 'x', isFalse);
    });

    test('trivial models cover every supported sort', () {
      final e = Engine();
      e.declareVar('b', const core.SortBool());
      e.declareVar('x', const core.SortInt());
      e.declareVar('r', const core.SortReal());
      e.declareVar('v', const core.SortBitVec(4));
      final r = e.checkSat();
      final m = r.model()!;
      expect(m.get('b'), equals(const ValueBool(false)));
      expect(m.get('x'), equals(ValueInt(BigInt.zero)));
      expect(m.get('r'), equals(ValueReal(BigInt.zero, BigInt.one)));
      expect(
          m.get('v'), equals(ValueBitVec(bits: [false, false, false, false])));
    });

    test('trivial model skips unsupported sorts', () {
      // Empty assertions return before the sort check; the trivial
      // model just omits what has no default.
      final e = Engine();
      e.declareVar(
          'a', const core.SortArray(idx: core.SortInt(), val: core.SortInt()));
      e.declareVar('huge', const core.SortBitVec(600));
      e.declareVar('x', const core.SortInt());
      final r = e.checkSat();
      expect(r.isSat(), isTrue);
      expect(r.model()!.get('a'), isNull);
      expect(r.model()!.get('huge'), isNull);
      expect(r.model()!.get('x'), equals(ValueInt(BigInt.zero)));
    });
  });

  group('engine dispatch', () {
    test('unsupported sort message names the variable', () {
      final e = Engine();
      e.declareVar('good', const core.SortInt());
      e.declareVar('bad', const core.SortReal());
      e.assertPred(core.PGe(const core.PVar('good'), core.PInt(BigInt.zero)));
      expect(unknownReason(e.checkSat()),
          contains('sort `bad` is not yet supported'));
    });

    test('oversize bitvec sort is unsupported', () {
      final e = Engine();
      e.declareVar('v', const core.SortBitVec(513));
      e.assertPred(const core.PBool(true));
      expect(unknownReason(e.checkSat()), contains('sort `v` is not yet'));
    });

    test('quantifier message', () {
      final e = Engine();
      e.assertPred(core.PExists(
          variable: 'x',
          sort: const core.SortInt(),
          body: core.PGe(const core.PVar('x'), core.PInt(BigInt.zero))));
      expect(unknownReason(e.checkSat()),
          contains('quantified predicates are not supported'));
    });

    test('bv int mix message', () {
      final e = Engine();
      e.declareVar('x', const core.SortInt());
      e.declareVar('v', const core.SortBitVec(4));
      e.assertPred(const core.PBool(true));
      expect(unknownReason(e.checkSat()), contains('BitVec mixed with Int'));
    });

    test('bv syntax without bv sorts still routes to bv', () {
      // `#b01` mentions no BitVec variable but must never reach LIA.
      final e = Engine();
      e.declareVar('x', const core.SortBool());
      e.assertPred(core.PEq(const core.PVar('#b01'), const core.PVar('#b01')));
      final r = e.checkSat();
      expect(r.isSat(), isTrue);
    });

    test('unsupported logic message', () {
      final e = Engine();
      e.declareVar('x', const core.SortBool());
      e.setLogic(core.Logic.LIA);
      e.assertPred(const core.PBool(true));
      expect(
          unknownReason(e.checkSat()),
          contains(
              'logic LIA is not yet supported (supported: QF_Bool, QF_LIA, QF_BV)'));
    });

    test('reset and snapshot', () {
      final e = Engine();
      e.declareVar('x', const core.SortInt());
      e.setLogic(core.Logic.QF_LIA);
      e.assertPred(core.PGt(const core.PVar('x'), core.PInt(BigInt.zero)));
      final snap = e.snapshot();
      e.assertPred(core.PLt(const core.PVar('x'), core.PInt(BigInt.zero)));
      expect(e.checkSat().isUnsat(), isTrue);
      // The snapshot is independent.
      expect(snap.checkSat().isSat(), isTrue);
      e.resetAssertions();
      expect(e.checkSat().isSat(), isTrue);
      e.resetAll();
      expect(e.checkSat().isSat(), isTrue);
    });
  });

  group('lia fragment violations', () {
    test('integer bound is exactly 2^62', () {
      final ok = (BigInt.one << 62);
      final over = (BigInt.one << 62) + BigInt.one;
      String? why(core.Predicate p) {
        final env = {'x': const core.SortInt()};
        return liaFragmentViolation(p, env);
      }

      expect(why(core.PLe(core.PVar('x'), core.PInt(ok))), isNull);
      expect(why(core.PLe(core.PVar('x'), core.PInt(over))),
          contains('beyond ±2^62'));
      expect(
          why(core.PLe(
              core.PVar('x'), core.PMul(coef: over, term: core.PVar('x')))),
          contains('beyond ±2^62'));
    });

    test('non integer arithmetic operand', () {
      final env = {
        'x': const core.SortInt(),
        'b': const core.SortBool(),
      };
      expect(
          liaFragmentViolation(
              core.PAdd([core.PVar('x'), core.PVar('b')]), env),
          contains('arithmetic on a Bool operand'));
    });

    test('unsupported terms name themselves', () {
      final env = {'x': const core.SortInt()};
      expect(
          liaFragmentViolation(
              core.PReal(core.Rational.fromInt(BigInt.one)), env),
          contains('unsupported term Real('));
      expect(
          liaFragmentViolation(
              core.PSelect(arr: core.PVar('x'), idx: core.PInt(BigInt.zero)),
              env),
          contains('unsupported term Select'));
    });

    test('non bool assertion sort', () {
      final env = {'x': const core.SortInt()};
      expect(liaFragmentViolation(core.PVar('x'), env),
          contains('assertion has sort Int, not Bool'));
    });

    test('unknown variable error passes through', () {
      final env = <String, core.Sort>{};
      expect(
          liaFragmentViolation(
              core.PLe(core.PVar('zzz'), core.PInt(BigInt.zero)), env),
          contains('unknown variable: zzz'));
    });
  });

  group('evaluator corners', () {
    test('real apply and missing vars are unknown', () {
      final m = Model();
      expect(evalIntOrBool(core.PReal(core.Rational.fromInt(BigInt.one)), m),
          equals(const EvalUnknown()));
      expect(evalIntOrBool(core.PApply(f: 'f', args: [core.PVar('x')]), m),
          equals(const EvalUnknown()));
      expect(evalIntOrBool(core.PVar('nope'), m), equals(const EvalUnknown()));
      expect(evalBool(core.PVar('nope'), m), isFalse);
      expect(truth(core.PVar('nope'), m), isNull);
      expect(truth(core.PInt(BigInt.zero), m), equals(false));
      expect(const EvalBool(true) == EvalInt(BigInt.zero), isFalse);
    });

    test('mixed eq and ite corners', () {
      final m = Model();
      m.insert('b', const ValueBool(true));
      // Bool(true) meets Int(1) by truth value.
      expect(
          evalIntOrBool(
              core.PEq(const core.PBool(true), core.PInt(BigInt.one)), m),
          equals(const EvalBool(true)));
      expect(
          evalIntOrBool(
              core.PNEq(core.PInt(BigInt.zero), const core.PBool(false)), m),
          equals(const EvalBool(false)));
      // Unknown condition, unknown arms.
      expect(
          evalIntOrBool(
              core.PIte(core.PVar('nope'), core.PVar('x'), core.PVar('y')), m),
          equals(const EvalUnknown()));
      // Decided condition takes one arm without touching the other.
      expect(
          evalIntOrBool(
              core.PIte(const core.PBool(true), core.PInt(BigInt.one),
                  core.PVar('nope')),
              m),
          equals(EvalInt(BigInt.one)));
    });

    test('eval result equality', () {
      expect(const EvalBool(true), equals(const EvalBool(true)));
      expect(EvalInt(BigInt.one), equals(EvalInt(BigInt.one)));
      expect(
          EvalInt(BigInt.one).hashCode, equals(EvalInt(BigInt.one).hashCode));
      expect(const EvalUnknown(), equals(const EvalUnknown()));
      expect(const EvalBool(true) == const EvalUnknown(), isFalse);
    });
  });

  group('debug strings', () {
    test('predicates match rust debug', () {
      expect(debugPredicate(const core.PVar('x')), equals('Var("x")'));
      expect(debugPredicate(core.PInt(BigInt.from(-7))), equals('Int(-7)'));
      expect(
          debugPredicate(
              core.PReal(core.Rational.of(BigInt.from(3), BigInt.from(4)))),
          equals('Real(Rational { num: 3, den: 4 })'));
      expect(debugPredicate(core.PNot(core.PAnd([core.PVar('x')]))),
          equals('Not(And([Var("x")]))'));
      expect(debugPredicate(core.PMul(coef: BigInt.two, term: core.PVar('y'))),
          equals('Mul { coef: 2, term: Var("y") }'));
      expect(
          debugPredicate(core.PForall(
              variable: 'x',
              sort: const core.SortArray(
                  idx: core.SortInt(), val: core.SortUninterpreted('U')),
              body: const core.PBool(true))),
          equals(
              'Forall { var: "x", sort: Array { idx: Int, val: Uninterpreted("U") }, body: Bool(true) }'));
      expect(debugSort(const core.SortBitVec(8)), equals('BitVec(8)'));
      expect(debugRational(core.Rational.of(BigInt.one, BigInt.two)),
          equals('Rational { num: 1, den: 2 }'));
    });

    test('strings escape like rust', () {
      expect(debugPredicate(core.PVar('a"b\nc\\d')),
          equals('Var("a\\"b\\nc\\\\d")'));
      expect(debugPredicate(core.PVar('tab\x7Fhereÿ')),
          equals('Var("tab\\u{7f}hereÿ")'));
      expect(debugPredicate(core.PVar('©')), equals('Var("©")'));
      // Spaces other than U+0020 escape; U+0020 does not. Built
      // from code points: these characters are invisible in source.
      String around(int cp) => 'a${String.fromCharCode(cp)}b';
      String want(String inner) => 'Var("a${inner}b")';
      expect(debugPredicate(core.PVar(around(0xA0))), equals(want(r'\u{a0}')));
      expect(
          debugPredicate(core.PVar(around(0x2000))), equals(want(r'\u{2000}')));
      expect(
          debugPredicate(core.PVar(around(0x202F))), equals(want(r'\u{202f}')));
      expect(
          debugPredicate(core.PVar(around(0x3000))), equals(want(r'\u{3000}')));
      expect(debugPredicate(core.PVar('a b')), equals('Var("a b")'));
      // Format characters escape.
      expect(debugPredicate(core.PVar(around(0xAD))), equals(want(r'\u{ad}')));
      expect(
          debugPredicate(core.PVar(around(0x200B))), equals(want(r'\u{200b}')));
      expect(
          debugPredicate(core.PVar(around(0xFEFF))), equals(want(r'\u{feff}')));
      // NUL gets the shorthand; other controls get \u{}.
      expect(debugPredicate(core.PVar(around(0x00))), equals(want(r'\0')));
      expect(debugPredicate(core.PVar(around(0x9F))), equals(want(r'\u{9f}')));
    });
  });

  group('sat tactic corners', () {
    test('empty clauses are sat with empty model', () {
      expect(solveClauses([], 100), equals(ClauseSat({})));
      final r = SatTactic.solve([], []);
      expect(r.model()!.isEmpty, isTrue);
    });

    test('clause answers compare', () {
      expect(ClauseSat({'a': true}), equals(ClauseSat({'a': true})));
      expect(ClauseSat({'a': true}).hashCode,
          equals(ClauseSat({'a': true}).hashCode));
      expect(ClauseSat({'a': true}), isNot(equals(ClauseSat({'a': false}))));
      expect(const ClauseUnsat(), equals(const ClauseUnsat()));
      expect(const ClauseUnknown('r'), equals(const ClauseUnknown('r')));
      expect(Literal.pos('a'), equals(Literal.pos('a')));
      expect(Literal.pos('a').hashCode, equals(Literal.pos('a').hashCode));
      expect(Literal.pos('a'), isNot(equals(Literal.neg('a'))));
    });

    test('nnf bound leaves charge two', () {
      expect(nnfSizeBound(const core.PBool(true)), equals(2));
      expect(nnfSizeBound(core.PVar('x')), equals(2));
      expect(nnfSizeBound(core.PNot(core.PVar('x'))), equals(6));
    });
  });

  group('lia tactic corners', () {
    test('linear forms', () {
      final ints = {'x', 'y'};
      final l = linearize(
          core.PSub(
              core.PAdd([
                core.PMul(coef: BigInt.two, term: core.PVar('x')),
                core.PInt(BigInt.from(3))
              ]),
              core.PVar('y')),
          ints)!;
      expect(l.terms, equals({'x': BigInt.two, 'y': BigInt.from(-1)}));
      expect(l.constant, equals(BigInt.from(3)));
      expect(linearize(core.PBool(true), ints), isNull);
    });

    test('atoms of every comparison', () {
      final ints = {'x'};
      List<int> lens(core.Predicate p) =>
          atomsLeZero(p, ints).map((l) => l.terms.length).toList();
      expect(
          lens(core.PLe(core.PVar('x'), core.PInt(BigInt.one))), equals([1]));
      expect(lens(core.PNot(core.PEq(core.PVar('x'), core.PInt(BigInt.one)))),
          isEmpty);
      expect(atomsLeZero(core.PVar('x'), ints), isEmpty);
    });

    test('mentions var in every corner', () {
      expect(mentionsVar(core.PReal(core.Rational.fromInt(BigInt.one)), 'x'),
          isFalse);
      expect(mentionsVar(core.PApply(f: 'f', args: [core.PVar('x')]), 'x'),
          isTrue);
      expect(
          mentionsVar(
              core.PForall(
                  variable: 'x',
                  sort: const core.SortInt(),
                  body: core.PVar('x')),
              'x'),
          isFalse,
          reason: 'bound occurrences do not count');
      expect(
          mentionsVar(
              core.PExists(
                  variable: 'y',
                  sort: const core.SortInt(),
                  body: core.PVar('x')),
              'x'),
          isTrue);
      expect(
          mentionsVar(
              core.PSelect(arr: core.PVar('a'), idx: core.PVar('x')), 'x'),
          isTrue);
      expect(
          mentionsVar(
              core.PStore(
                  arr: core.PVar('a'),
                  idx: core.PVar('x'),
                  val: core.PVar('v')),
              'v'),
          isTrue);
      expect(
          mentionsVar(
              core.PIte(core.PVar('x'), core.PVar('y'), core.PVar('z')), 'z'),
          isTrue);
    });

    test('eval as const ite', () {
      final a = {'x': BigInt.from(3)};
      expect(
          evalAsConst(
              core.PIte(const core.PBool(true), core.PVar('x'), core.PVar('y')),
              a),
          equals(BigInt.from(3)));
      expect(
          evalAsConst(
              core.PIte(core.PVar('c'), core.PVar('x'), core.PVar('y')), a),
          isNull);
      expect(evalAsConst(core.PBool(true), a), isNull);
    });

    test('propagated contradiction', () {
      final r = propagateIntervals([core.PBool(true)], <String>{});
      expect(r, isA<PropagatedBounds>());
    });
  });

  group('bv tactic corners', () {
    test('term copy is independent', () {
      final e = {
        'x': const core.SortBitVec(4),
      };
      final l = Lowering(e);
      final t1 = l.term(core.PVar('x'));
      final t2 = l.term(core.PVar('x'));
      expect(identical(t1, t2), isFalse);
    });

    test('lowering names are sorted', () {
      final e = {
        'zebra': const core.SortBool(),
        'apple': const core.SortBool(),
      };
      final l = Lowering(e);
      expect([for (final v in l.vars) v.$1], equals(['apple', 'zebra']));
      expect(l.index['apple'], equals(0));
    });

    test('estimates are monotone', () {
      expect(divisionGateEstimate(0), equals(0));
      expect(divisionGateEstimate(1), equals(16 + 64));
      expect(multiplicationGateEstimate(0), equals(0));
      expect(multiplicationAndCallEstimate(0), equals(0));
      expect(multiplicationAndCallEstimate(1), equals(10));
    });

    test('call estimate saturates at huge widths', () {
      expect(
          multiplicationAndCallEstimate(1 << 62), equals(0x7FFFFFFFFFFFFFFF));
    });
  });

  group('coverage corners', () {
    final maxI128 = (BigInt.one << 127) - BigInt.one;
    final minI128 = -(BigInt.one << 127);

    test('results and values compare and hash', () {
      final m = Model()..insert('x', ValueInt(BigInt.one));
      expect(Sat(m), equals(Sat(m)));
      expect(Sat(m).hashCode, equals(Sat(m).hashCode));
      expect(Sat(m), isNot(equals(const Unsat())));
      expect(const Unsat(), equals(const Unsat()));
      expect(const Unsat().hashCode, equals(0x005a7));
      expect(const Unknown('r'), equals(const Unknown('r')));
      expect(const Unknown('r').hashCode, equals('r'.hashCode));
      expect(const Unknown('r'), isNot(equals(const Unknown('s'))));
      expect(ValueReal(BigInt.one, BigInt.two),
          equals(ValueReal(BigInt.one, BigInt.two)));
      expect(ValueReal(BigInt.one, BigInt.two).hashCode,
          equals(Object.hash(BigInt.one, BigInt.two)));
      expect(ValueReal(BigInt.one, BigInt.two),
          isNot(equals(ValueReal(BigInt.one, BigInt.from(3)))));
      expect(ValueBitVec(bits: [true]), equals(ValueBitVec(bits: [true])));
      expect(
          ValueBitVec(bits: [true]).hashCode, equals(Object.hashAll([true])));
      expect(
          ValueBitVec(bits: [true]), isNot(equals(ValueBitVec(bits: [false]))));
      expect(const EvalBool(true), equals(const EvalBool(true)));
      expect(const EvalBool(true).hashCode, equals(true.hashCode));
      expect(const EvalUnknown(), equals(const EvalUnknown()));
      expect(const EvalUnknown().hashCode, equals(0xE1A1));
    });

    test('eval bool reads integers as nonzero', () {
      expect(evalBool(core.PInt(BigInt.from(5)), Model()), isTrue);
      expect(evalBool(core.PInt(BigInt.zero), Model()), isFalse);
    });

    test('bv syntax walk visits every shape', () {
      core.Predicate p = core.PVar('x');
      expect(mentionsBvSyntax(p), isFalse);
      expect(mentionsBvSyntax(core.PApply(f: 'f', args: [core.PVar('x')])),
          isFalse);
      expect(mentionsBvSyntax(core.PApply(f: 'bvadd', args: [])), isTrue);
      expect(mentionsBvSyntax(core.PApply(f: '_', args: [])), isTrue);
      expect(
          mentionsBvSyntax(core.PForall(
              variable: 'q', sort: const core.SortInt(), body: core.PVar('x'))),
          isFalse);
      expect(
          mentionsBvSyntax(core.PExists(
              variable: 'q', sort: const core.SortInt(), body: core.PVar('x'))),
          isFalse);
      expect(
          mentionsBvSyntax(
              core.PSelect(arr: core.PVar('a'), idx: core.PVar('x'))),
          isFalse);
      expect(
          mentionsBvSyntax(core.PStore(
              arr: core.PVar('a'), idx: core.PVar('i'), val: core.PVar('x'))),
          isFalse);
      expect(p, equals(core.PVar('x')));
    });

    test('quantifier search visits select and store', () {
      expect(
          hasQuantifier(core.PSelect(arr: core.PVar('a'), idx: core.PVar('i'))),
          isFalse);
      expect(
          hasQuantifier(core.PSelect(
              arr: core.PForall(
                  variable: 'q',
                  sort: const core.SortInt(),
                  body: core.PVar('q')),
              idx: core.PVar('i'))),
          isTrue);
      expect(
          hasQuantifier(core.PStore(
              arr: core.PVar('a'), idx: core.PVar('i'), val: core.PVar('v'))),
          isFalse);
      expect(
          hasQuantifier(core.PStore(
              arr: core.PVar('a'),
              idx: core.PVar('i'),
              val: core.PExists(
                  variable: 'q',
                  sort: const core.SortInt(),
                  body: core.PVar('q')))),
          isTrue);
    });

    test('fragment violation reports deep predicates', () {
      core.Predicate p = core.PVar('x');
      for (var i = 0; i < 600; i++) {
        p = core.PNot(p);
      }
      expect(liaFragmentViolation(p, {}), contains('MAX_PREDICATE_DEPTH'));
    });

    test('debug strings render every shape', () {
      expect(
          debugPredicate(core.PApply(
              f: 'f', args: [const core.PBool(true), core.PVar('x')])),
          equals('Apply { f: "f", args: [Bool(true), Var("x")] }'));
      expect(
          debugPredicate(
              core.PIff(const core.PBool(true), const core.PBool(false))),
          equals('Iff(Bool(true), Bool(false))'));
      expect(
          debugPredicate(
              core.PSub(core.PInt(BigInt.one), core.PInt(BigInt.two))),
          equals('Sub(Int(1), Int(2))'));
      expect(
          debugPredicate(core.PExists(
              variable: 'x', sort: const core.SortInt(), body: core.PVar('x'))),
          equals('Exists { var: "x", sort: Int, body: Var("x") }'));
      expect(
          debugPredicate(core.PStore(
              arr: core.PVar('a'), idx: core.PVar('i'), val: core.PVar('v'))),
          equals('Store { arr: Var("a"), idx: Var("i"), val: Var("v") }'));
      expect(debugSort(const core.SortBool()), equals('Bool'));
      expect(debugSort(const core.SortReal()), equals('Real'));
    });

    test('debug strings escape separators and private use', () {
      expect(debugPredicate(core.PVar('a\tb\rc')), equals('Var("a\\tb\\rc")'));
      expect(debugPredicate(core.PVar(String.fromCharCode(0x2028))),
          equals('Var("\\u{2028}")'));
      expect(debugPredicate(core.PVar(String.fromCharCode(0x100000))),
          equals('Var("\\u{100000}")'));
    });

    test('search windows clamp at the i128 edges', () {
      var r = LiaTactic.solve(
          [core.PGe(core.PVar('x'), core.PInt(maxI128 - BigInt.from(5)))],
          ['x'],
          []);
      expect(r.isSat(), isTrue);
      r = LiaTactic.solve(
          [core.PLe(core.PVar('x'), core.PInt(minI128 + BigInt.from(5)))],
          ['x'],
          []);
      expect(r.isSat(), isTrue);
      r = LiaTactic.solve(
          [core.PGe(core.PVar('x'), core.PInt(minI128 - BigInt.from(2000)))],
          ['x'],
          []);
      expect(r.isSat(), isTrue);
      r = LiaTactic.solve(
          [core.PLe(core.PVar('x'), core.PInt(maxI128 + BigInt.from(5000)))],
          ['x'],
          []);
      expect(r.isSat(), isTrue);
    });

    test('linearize refuses every nonlinear shape', () {
      final ints = {'x'};
      expect(linearize(core.PAdd([const core.PBool(true)]), ints), isNull);
      expect(
          linearize(
              core.PAdd([core.PInt(maxI128), core.PInt(BigInt.one)]), ints),
          isNull);
      expect(linearize(core.PSub(core.PVar('y'), core.PInt(BigInt.one)), ints),
          isNull);
      expect(linearize(core.PMul(coef: BigInt.two, term: core.PVar('y')), ints),
          isNull);
      expect(
          linearize(
              core.PMul(
                  coef: maxI128,
                  term: core.PMul(coef: BigInt.two, term: core.PVar('x'))),
              ints),
          isNull);
      expect(
          linearize(
              core.PSub(core.PInt(BigInt.zero),
                  core.PMul(coef: minI128, term: core.PVar('x'))),
              ints),
          isNull);
      expect(
          linearize(
              core.PAdd([
                core.PMul(coef: maxI128, term: core.PVar('x')),
                core.PVar('x')
              ]),
              ints),
          isNull);
      expect(linearize(core.PVar('y'), ints), isNull);
    });

    test('ceil div refuses min over minus one', () {
      expect(ceilDiv(minI128, BigInt.from(-1)), isNull);
      expect(ceilDiv(BigInt.from(7), BigInt.from(2)), equals(BigInt.from(4)));
    });

    test('propagation stops past the visit budget', () {
      final vars = [for (var i = 0; i <= 1000000; i++) core.PVar('v$i')];
      final r = propagateIntervals(
          [core.PLe(core.PAdd(vars), core.PInt(BigInt.zero))],
          {for (var i = 0; i <= 1000000; i++) 'v$i'});
      expect(r, isA<PropagatedBounds>());
    });

    test('propagation skips atoms whose sums overflow', () {
      final names = ['x1', 'x2', 'x3', 'x4'];
      final constraints = <core.Predicate>[
        for (final n in names) core.PGe(core.PVar(n), core.PInt(maxI128)),
        core.PLe(core.PAdd([for (final n in names) core.PVar(n)]),
            core.PInt(maxI128)),
      ];
      final r = propagateIntervals(constraints, names.toSet());
      expect(r, isA<PropagatedBounds>());
      expect((r as PropagatedBounds).bounds, hasLength(4));
    });

    test('mentions var descends into iff', () {
      expect(
          mentionsVar(core.PIff(core.PVar('x'), const core.PBool(true)), 'x'),
          isTrue);
      expect(
          mentionsVar(core.PIff(core.PVar('y'), const core.PBool(true)), 'x'),
          isFalse);
    });

    test('ground check descends into exotic shapes', () {
      final cases = <core.Predicate>[
        core.PApply(f: 'f', args: [core.PInt(BigInt.one)]),
        core.PForall(
            variable: 'q',
            sort: const core.SortInt(),
            body: const core.PBool(true)),
        core.PExists(
            variable: 'q',
            sort: const core.SortInt(),
            body: const core.PBool(true)),
        core.PSelect(arr: core.PInt(BigInt.one), idx: core.PInt(BigInt.two)),
        core.PStore(
            arr: core.PInt(BigInt.one),
            idx: core.PInt(BigInt.two),
            val: core.PInt(BigInt.from(3))),
      ];
      for (final exotic in cases) {
        final r = LiaTactic.solve(
            [core.PGe(core.PVar('x'), core.PInt(BigInt.zero)), exotic],
            ['x'],
            []);
        expect(r.isUnknown(), isTrue, reason: 'for $exotic');
      }
    });

    test('eval as const refuses overflowing sums', () {
      expect(
          evalAsConst(
              core.PAdd([core.PInt(maxI128), core.PInt(BigInt.one)]), {}),
          isNull);
    });

    test('literals and answers print and hash', () {
      expect(Literal.pos('a').toString(),
          equals('Literal { var: "a", positive: true }'));
      expect(const ClauseUnsat().hashCode, equals(0xc1a5e));
      expect(const ClauseUnknown('r').hashCode, equals('r'.hashCode));
    });

    test('cnf blowup degrades to unknown', () {
      core.Predicate andOf(String prefix, int n) =>
          core.PAnd([for (var i = 0; i < n; i++) core.PVar('$prefix$i')]);
      final r = SatTactic.solve([
        core.POr([andOf('a', 100), andOf('b', 100)])
      ], [
        for (var i = 0; i < 100; i++) 'a$i',
        for (var i = 0; i < 100; i++) 'b$i'
      ]);
      expect(unknownReason(r), contains('CNF clause limit'));
    });

    test('nnf bound saturates on deep iff chains', () {
      core.Predicate p = core.PVar('x');
      for (var i = 0; i < 100; i++) {
        p = core.PIff(p, core.PVar('y$i'));
      }
      expect(nnfSizeBound(p), equals(0x7FFFFFFFFFFFFFFF));
    });

    test('true literals discharge their clause', () {
      expect(collectClauses(core.POr([const core.PBool(true), core.PVar('a')])),
          isEmpty);
    });

    test('a quarter million variables trips the node cap', () {
      final env = {
        for (var i = 0; i < 260000; i++) 'v$i': const core.SortBool()
      };
      final r = BvTactic.solve([], env);
      expect(unknownReason(r), contains('exceeds MAX_AIG_NODES (250000)'));
    });

    test('two million hash-consed gates trip the work cap', () {
      final l = Lowering(
          {'x': const core.SortBitVec(1), 'y': const core.SortBitVec(1)});
      final p = core.PApply(f: 'bvand', args: [core.PVar('x'), core.PVar('y')]);
      Object? thrown;
      try {
        for (var i = 0; i < 2100000; i++) {
          l.term(p);
        }
      } on Object catch (e) {
        thrown = e;
      }
      expect(thrown.toString(), contains('exceeds MAX_GATE_CALLS (2000000)'));
      expect(l.aig.numNodes(), lessThan(100));
    });
  });
}
