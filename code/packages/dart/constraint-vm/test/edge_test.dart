/// Edge cases the reference suite does not pin: every error
/// value, config/output corners, VM state handling (reset, scopes,
/// limits interplay), builder extras, and top-level error paths.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart'
    as eng;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart'
    as ins;
import 'package:coding_adventures_constraint_vm/constraint_vm.dart';
import 'package:test/test.dart';

void main() {
  group('error values', () {
    test('errors compare hash and print', () {
      expect(const VmNoModel(), equals(const VmNoModel()));
      expect(const VmNoModel().hashCode, equals(0x0de1));
      expect(
        const VmNoModel().toString(),
        equals('get-model: last check-sat was not SAT'),
      );
      expect(const VmNoUnsatCore(), equals(const VmNoUnsatCore()));
      expect(const VmNoUnsatCore().hashCode, equals(0xC0E));
      expect(
        const VmNoUnsatCore().toString(),
        equals('get-unsat-core: last check-sat was not UNSAT'),
      );
      expect(const VmNoPriorCheckSat(), equals(const VmNoPriorCheckSat()));
      expect(const VmNoPriorCheckSat().hashCode, equals(0x9C));
      expect(
        const VmNoPriorCheckSat().toString(),
        equals('get-model/get-unsat-core: no prior check-sat'),
      );
      expect(const VmUnmatchedPop(), equals(const VmUnmatchedPop()));
      expect(const VmUnmatchedPop().hashCode, equals(0x90));
      expect(
        const VmUnmatchedPop().toString(),
        equals('pop: no matching push'),
      );
      expect(const VmLimitExceeded('x'), equals(const VmLimitExceeded('x')));
      expect(
        const VmLimitExceeded('x'),
        isNot(equals(const VmLimitExceeded('y'))),
      );
      expect(const VmLimitExceeded('x').hashCode, equals('x'.hashCode));
      expect(
        const VmLimitExceeded('x').toString(),
        equals('limit exceeded: x'),
      );
      expect(const VmEngineError('x'), equals(const VmEngineError('x')));
      expect(const VmEngineError('x'), isNot(equals(const VmEngineError('y'))));
      expect(const VmEngineError('x').hashCode, equals('x'.hashCode));
      expect(const VmEngineError('x').toString(), equals('engine error: x'));
      // Distinct variants never compare equal.
      expect(const VmNoModel(), isNot(equals(const VmNoUnsatCore())));
      expect(
        const VmLimitExceeded('x'),
        isNot(equals(const VmEngineError('x'))),
      );
      // Errors are exceptions.
      expect(const VmNoModel(), isA<Exception>());
    });
  });

  group('config and output corners', () {
    test('config defaults', () {
      final c = Config();
      expect(c.maxInstrs, equals(10000));
      expect(c.maxScopeDepth, equals(100));
      expect(c.maxAssertions, equals(10000));
    });

    test('config fields are mutable', () {
      final c = Config(maxInstrs: 3);
      expect(c.maxInstrs, equals(3));
      c.maxInstrs = 5;
      expect(c.maxInstrs, equals(5));
    });

    test('empty output accessors are null', () {
      final out = VmOutput();
      expect(out.lastSatResult(), isNull);
      expect(out.lastModel(), isNull);
      expect(out.instructionsExecuted, equals(0));
    });

    test('instruction count is exact', () {
      final prog = ins.Program([
        const ins.Echo(msg: 'a'),
        const ins.CheckSat(),
      ]);
      final out = Vm().execute(prog);
      expect(out.instructionsExecuted, equals(2));
    });

    test('models accumulate in order', () {
      final prog = ins.Program([
        ins.DeclareVar(name: 'x', sort: const core.SortInt()),
        const ins.CheckSat(),
        const ins.GetModel(),
        const ins.GetModel(),
      ]);
      final out = Vm().execute(prog);
      expect(out.models.length, equals(2));
      expect(out.models[0], equals(out.models[1]));
    });
  });

  group('vm state handling', () {
    test('execute continues state across programs', () {
      final vm = Vm();
      vm.execute(
        ins.Program([
          ins.DeclareVar(name: 'x', sort: const core.SortInt()),
          ins.Assert(pred: core.PGe(core.PVar('x'), core.PInt(BigInt.zero))),
        ]),
      );
      // No reset: the second program sees x and its assertion.
      final out = vm.execute(ins.Program([const ins.CheckSat()]));
      expect(out.lastSatResult()!.isSat(), isTrue);
      expect(out.instructionsExecuted, equals(1));
    });

    test('reset clears everything', () {
      final vm = Vm();
      vm.execute(
        ins.Program([
          ins.DeclareVar(name: 'x', sort: const core.SortInt()),
          ins.Assert(
            pred: core.PGe(core.PVar('x'), core.PInt(BigInt.from(10))),
          ),
          ins.Assert(pred: core.PLe(core.PVar('x'), core.PInt(BigInt.from(5)))),
          const ins.CheckSat(),
          const ins.PushScope(),
        ]),
      );
      vm.reset();
      final out = vm.execute(ins.Program([const ins.CheckSat()]));
      expect(out.lastSatResult()!.isSat(), isTrue);
      // The pushed scope is gone too.
      expect(
        () => vm.execute(ins.Program.unchecked([const ins.PopScope()])),
        throwsA(isA<VmUnmatchedPop>()),
      );
    });

    test('reset instruction clears the scope stack', () {
      final prog = ins.Program.unchecked([
        const ins.PushScope(),
        const ins.Reset(),
        const ins.PopScope(),
      ]);
      expect(() => Vm().execute(prog), throwsA(isA<VmUnmatchedPop>()));
    });

    test('pop clears the last check sat', () {
      final prog = ins.Program([
        ins.DeclareVar(name: 'x', sort: const core.SortInt()),
        const ins.CheckSat(),
        const ins.PushScope(),
        const ins.PopScope(),
        const ins.GetModel(),
      ]);
      expect(
        () => Vm().execute(prog),
        throwsA(equals(const VmNoPriorCheckSat())),
      );
    });

    test('pop restores the assertion budget', () {
      final vm = Vm.withConfig(Config(maxAssertions: 2));
      final eaten = ins.Program([
        ins.DeclareVar(name: 'x', sort: const core.SortInt()),
        ins.Assert(pred: const core.PBool(true)),
        const ins.PushScope(),
        ins.Assert(pred: const core.PBool(true)), // 2nd, inside scope
        const ins.PopScope(), // budget restored to 1
        ins.Assert(pred: const core.PBool(true)), // 2nd again: fine
      ]);
      expect(() => vm.execute(eaten), returnsNormally);
      // But one more assertion trips the limit.
      expect(
        () =>
            vm.execute(ins.Program([ins.Assert(pred: const core.PBool(true))])),
        throwsA(isA<VmLimitExceeded>()),
      );
    });

    test('get model after unknown errors', () {
      // Undeclared variable → the engine answers Unknown.
      final prog = ins.Program([
        ins.DeclareVar(name: 'x', sort: const core.SortInt()),
        ins.Assert(pred: core.PEq(core.PVar('zzz'), core.PVar('zzz'))),
        const ins.CheckSat(),
        const ins.GetModel(),
      ]);
      expect(() => Vm().execute(prog), throwsA(equals(const VmNoModel())));
    });

    test('get unsat core after unsat succeeds silently', () {
      // v1: empty core, no error.
      final prog = ins.Program([
        ins.DeclareVar(name: 'x', sort: const core.SortInt()),
        ins.Assert(pred: core.PGe(core.PVar('x'), core.PInt(BigInt.from(10)))),
        ins.Assert(pred: core.PLe(core.PVar('x'), core.PInt(BigInt.from(5)))),
        const ins.CheckSat(),
        const ins.GetUnsatCore(),
      ]);
      final out = Vm().execute(prog);
      expect(out.satResults.length, equals(1));
      expect(out.satResults[0].isUnsat(), isTrue);
    });

    test('get unsat core after unknown errors', () {
      final prog = ins.Program([
        ins.DeclareVar(name: 'x', sort: const core.SortInt()),
        ins.Assert(pred: core.PEq(core.PVar('zzz'), core.PVar('zzz'))),
        const ins.CheckSat(),
        const ins.GetUnsatCore(),
      ]);
      expect(() => Vm().execute(prog), throwsA(equals(const VmNoUnsatCore())));
    });

    test('limit messages name their bounds', () {
      VmError run(Config c, List<ins.ConstraintInstr> instrs) {
        try {
          Vm.withConfig(c).execute(ins.Program.unchecked(instrs));
        } on VmError catch (e) {
          return e;
        }
        fail('expected a limit error');
      }

      expect(
        run(Config(maxInstrs: 1), [
          const ins.Echo(msg: 'a'),
          const ins.Echo(msg: 'b'),
        ]),
        equals(const VmLimitExceeded('instruction limit (1) exceeded')),
      );
      expect(
        run(Config(maxAssertions: 0), [
          ins.Assert(pred: const core.PBool(true)),
        ]),
        equals(const VmLimitExceeded('assertion limit (0) exceeded')),
      );
      expect(
        run(Config(maxScopeDepth: 0), [const ins.PushScope()]),
        equals(const VmLimitExceeded('scope depth limit (0) exceeded')),
      );
    });
  });

  group('builder extras', () {
    test('assert eq int and raw push', () {
      final prog = ProgramBuilder()
          .declareInt('x')
          .assertEqInt('x', BigInt.from(7))
          .push(const ins.CheckSat())
          .push(const ins.GetModel())
          .build();
      final m = Vm().execute(prog).lastModel()!;
      expect((m.get('x')! as eng.ValueInt).value, equals(BigInt.from(7)));
    });

    test('declare bool and raw assert pred', () {
      final prog = ProgramBuilder()
          .declareBool('p')
          .assertPred(core.PVar('p'))
          .checkSat()
          .getModel()
          .build();
      final m = Vm().execute(prog).lastModel()!;
      expect(m.get('p'), equals(const eng.ValueBool(true)));
    });

    test('builder chains return the same builder', () {
      final b = ProgramBuilder();
      expect(identical(b.declareInt('x'), b), isTrue);
      expect(identical(b.checkSat(), b), isTrue);
    });
  });

  group('top level error paths', () {
    test('check sat propagates vm errors', () {
      final prog = ins.Program.unchecked([const ins.PopScope()]);
      expect(() => checkSat(prog), throwsA(isA<VmUnmatchedPop>()));
    });

    test('get model propagates vm errors', () {
      final prog = ins.Program.unchecked([const ins.PopScope()]);
      expect(() => getModel(prog), throwsA(isA<VmUnmatchedPop>()));
    });

    test('get model returns null without get model', () {
      final prog = ins.Program([
        ins.DeclareVar(name: 'x', sort: const core.SortInt()),
        const ins.CheckSat(),
      ]);
      expect(getModel(prog), isNull);
    });

    test('get model returns null after unsat', () {
      final prog = ins.Program([
        ins.DeclareVar(name: 'x', sort: const core.SortInt()),
        ins.Assert(pred: core.PGe(core.PVar('x'), core.PInt(BigInt.from(10)))),
        ins.Assert(pred: core.PLe(core.PVar('x'), core.PInt(BigInt.from(5)))),
        const ins.CheckSat(),
        const ins.GetModel(),
      ]);
      // GetModel after UNSAT is itself an error, propagated out.
      expect(() => getModel(prog), throwsA(isA<VmNoModel>()));
    });
  });
}
