/// Mirrors of the reference `constraint-vm` unit tests (24 tests).
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart'
    as eng;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart'
    as ins;
import 'package:coding_adventures_constraint_vm/constraint_vm.dart';
import 'package:test/test.dart';

ins.ConstraintInstr _declareInt(String name) =>
    ins.DeclareVar(name: name, sort: const core.SortInt());

ins.ConstraintInstr _declareBool(String name) =>
    ins.DeclareVar(name: name, sort: const core.SortBool());

ins.ConstraintInstr _assertGe(String name, int n) =>
    ins.Assert(pred: core.PGe(core.PVar(name), core.PInt(BigInt.from(n))));

ins.ConstraintInstr _assertLe(String name, int n) =>
    ins.Assert(pred: core.PLe(core.PVar(name), core.PInt(BigInt.from(n))));

ins.Program _checkedProgram(List<ins.ConstraintInstr> instrs) =>
    ins.Program(instrs);

void main() {
  group('basic execution', () {
    test('empty program returns empty output', () {
      final prog = _checkedProgram([]);
      final out = Vm().execute(prog);
      expect(out.satResults.length, equals(0));
      expect(out.instructionsExecuted, equals(0));
    });

    test('check sat trivially sat', () {
      final prog = _checkedProgram([_declareInt('x'), const ins.CheckSat()]);
      final out = Vm().execute(prog);
      expect(out.satResults.length, equals(1));
      expect(out.lastSatResult()!.isSat(), isTrue);
    });

    test('lia range sat with model', () {
      // x ≥ 0 ∧ x ≤ 100 → SAT; get-model returns an x in range.
      final prog = _checkedProgram([
        const ins.SetLogic(logic: core.Logic.QF_LIA),
        _declareInt('x'),
        _assertGe('x', 0),
        _assertLe('x', 100),
        const ins.CheckSat(),
        const ins.GetModel(),
      ]);
      final out = Vm().execute(prog);
      expect(out.lastSatResult()!.isSat(), isTrue);
      final m = out.lastModel()!;
      final x = (m.get('x')! as eng.ValueInt).value;
      expect(
        x >= BigInt.zero && x <= BigInt.from(100),
        isTrue,
        reason: 'x=$x not in [0,100]',
      );
    });

    test('lia contradiction unsat', () {
      // x ≥ 10 ∧ x ≤ 5 → UNSAT.
      final prog = _checkedProgram([
        _declareInt('x'),
        _assertGe('x', 10),
        _assertLe('x', 5),
        const ins.CheckSat(),
      ]);
      final out = Vm().execute(prog);
      expect(out.lastSatResult()!.isUnsat(), isTrue);
    });

    test('echo appends to trace', () {
      final prog = _checkedProgram([
        const ins.Echo(msg: 'hello'),
        const ins.Echo(msg: 'world'),
      ]);
      final out = Vm().execute(prog);
      expect(out.trace, equals(['hello', 'world']));
    });
  });

  group('get model errors', () {
    test('get model before check sat errors', () {
      final prog = _checkedProgram([_declareInt('x'), const ins.GetModel()]);
      expect(
        () => Vm().execute(prog),
        throwsA(equals(const VmNoPriorCheckSat())),
      );
    });

    test('get model after unsat errors', () {
      final prog = _checkedProgram([
        _declareInt('x'),
        _assertGe('x', 10),
        _assertLe('x', 5),
        const ins.CheckSat(),
        const ins.GetModel(),
      ]);
      expect(() => Vm().execute(prog), throwsA(equals(const VmNoModel())));
    });

    test('get unsat core before check sat errors', () {
      final prog = _checkedProgram([
        _declareInt('x'),
        const ins.GetUnsatCore(),
      ]);
      expect(
        () => Vm().execute(prog),
        throwsA(equals(const VmNoPriorCheckSat())),
      );
    });

    test('get unsat core after sat errors', () {
      final prog = _checkedProgram([
        _declareInt('x'),
        const ins.CheckSat(),
        const ins.GetUnsatCore(),
      ]);
      expect(() => Vm().execute(prog), throwsA(equals(const VmNoUnsatCore())));
    });
  });

  group('push pop scope', () {
    test('push pop restores state', () {
      // Declare x ∈ [0,100]. Push. Assert x ∈ [0,-1] (UNSAT).
      // Pop. Check SAT again → should be SAT.
      final prog = _checkedProgram([
        _declareInt('x'),
        _assertGe('x', 0),
        _assertLe('x', 100),
        const ins.CheckSat(), // SAT
        const ins.PushScope(),
        _assertGe('x', 200), // Contradiction
        const ins.CheckSat(), // UNSAT
        const ins.PopScope(),
        const ins.CheckSat(), // SAT again
      ]);
      final out = Vm().execute(prog);
      expect(out.satResults.length, equals(3));
      expect(out.satResults[0].isSat(), isTrue);
      expect(out.satResults[1].isUnsat(), isTrue);
      expect(out.satResults[2].isSat(), isTrue);
    });

    test('unmatched pop errors', () {
      // Program.new would normally catch this, but we use
      // unchecked to bypass validation for this error test.
      final prog = ins.Program.unchecked([const ins.PopScope()]);
      expect(() => Vm().execute(prog), throwsA(equals(const VmUnmatchedPop())));
    });
  });

  group('reset', () {
    test('reset clears assertions', () {
      final prog = _checkedProgram([
        _declareInt('x'),
        _assertGe('x', 10),
        _assertLe('x', 5), // contradiction
        const ins.CheckSat(), // UNSAT
        const ins.Reset(),
        _declareInt('y'),
        const ins.CheckSat(), // SAT (fresh state)
      ]);
      final out = Vm().execute(prog);
      expect(out.satResults.length, equals(2));
      expect(out.satResults[0].isUnsat(), isTrue);
      expect(out.satResults[1].isSat(), isTrue);
    });
  });

  group('resource limits', () {
    test('instruction limit exceeded', () {
      final config = Config(maxInstrs: 3);
      final prog = _checkedProgram([
        const ins.Echo(msg: 'a'),
        const ins.Echo(msg: 'b'),
        const ins.Echo(msg: 'c'),
        const ins.Echo(msg: 'd'), // 4th → limit exceeded
      ]);
      expect(
        () => Vm.withConfig(config).execute(prog),
        throwsA(isA<VmLimitExceeded>()),
      );
    });

    test('scope depth limit exceeded', () {
      final config = Config(maxScopeDepth: 2);
      // Push 3 times — third should fail.
      final prog = ins.Program.unchecked([
        const ins.PushScope(),
        const ins.PushScope(),
        const ins.PushScope(), // 3rd → limit exceeded
      ]);
      expect(
        () => Vm.withConfig(config).execute(prog),
        throwsA(isA<VmLimitExceeded>()),
      );
    });

    test('assertion limit exceeded', () {
      final config = Config(maxAssertions: 2);
      final prog = _checkedProgram([
        _declareInt('x'),
        _assertGe('x', 0),
        _assertLe('x', 10),
        _assertGe('x', 1), // 3rd assertion → limit exceeded
      ]);
      expect(
        () => Vm.withConfig(config).execute(prog),
        throwsA(isA<VmLimitExceeded>()),
      );
    });
  });

  group('convenience functions', () {
    test('check sat fn works', () {
      final prog = _checkedProgram([
        _declareInt('x'),
        _assertGe('x', 0),
        const ins.CheckSat(),
      ]);
      final r = checkSat(prog);
      expect(r.isSat(), isTrue);
    });

    test('check sat fn no check sat returns unknown', () {
      final prog = _checkedProgram([_declareInt('x')]);
      final r = checkSat(prog);
      expect(r.isUnknown(), isTrue);
    });

    test('get model fn works', () {
      final prog = _checkedProgram([
        _declareInt('x'),
        _assertGe('x', 5),
        _assertLe('x', 5),
        const ins.CheckSat(),
        const ins.GetModel(),
      ]);
      final m = getModel(prog)!;
      expect((m.get('x')! as eng.ValueInt).value, equals(BigInt.from(5)));
    });
  });

  group('bool variables', () {
    test('bool var sat with model', () {
      final prog = _checkedProgram([
        _declareBool('flag'),
        ins.Assert(pred: core.PVar('flag')),
        const ins.CheckSat(),
        const ins.GetModel(),
      ]);
      final out = Vm().execute(prog);
      expect(out.lastSatResult()!.isSat(), isTrue);
      final m = out.lastModel()!;
      final val = (m.get('flag')! as eng.ValueBool).value;
      expect(val, isTrue);
    });
  });

  group('program builder', () {
    test('builder basic', () {
      final prog = ProgramBuilder()
          .setLogic(core.Logic.QF_LIA)
          .declareInt('x')
          .assertGeInt('x', BigInt.zero)
          .assertLeInt('x', BigInt.from(127))
          .checkSat()
          .getModel()
          .build();

      final out = Vm().execute(prog);
      expect(out.lastSatResult()!.isSat(), isTrue);
      final x = (out.lastModel()!.get('x')! as eng.ValueInt).value;
      expect(x >= BigInt.zero && x <= BigInt.from(127), isTrue);
    });

    test('builder push pop', () {
      final prog = ProgramBuilder()
          .declareInt('x')
          .assertGeInt('x', BigInt.zero)
          .assertLeInt('x', BigInt.from(100))
          .checkSat()
          .pushScope()
          .assertGeInt('x', BigInt.from(200))
          .checkSat()
          .popScope()
          .checkSat()
          .build();

      final out = Vm().execute(prog);
      expect(out.satResults.length, equals(3));
      expect(out.satResults[0].isSat(), isTrue);
      expect(out.satResults[1].isUnsat(), isTrue);
      expect(out.satResults[2].isSat(), isTrue);
    });

    test('builder echo', () {
      final prog = ProgramBuilder().echo('step 1').echo('step 2').build();
      final out = Vm().execute(prog);
      expect(out.trace, equals(['step 1', 'step 2']));
    });
  });

  group('multiple check sat', () {
    test('multiple check sat accumulate', () {
      // Flip satisfiability by pushing / adding / popping.
      final prog = ProgramBuilder()
          .declareInt('x')
          .assertGeInt('x', BigInt.zero)
          .assertLeInt('x', BigInt.from(10))
          .checkSat() // SAT
          .pushScope()
          .assertGeInt('x', BigInt.from(100)) // contradiction
          .checkSat() // UNSAT
          .popScope()
          .checkSat() // SAT again
          .build();

      final out = Vm().execute(prog);
      expect(out.satResults.length, equals(3));
      final kinds = out.satResults
          .map(
            (r) => r.isSat()
                ? 'sat'
                : r.isUnsat()
                ? 'unsat'
                : 'unknown',
          )
          .toList();
      expect(kinds, equals(['sat', 'unsat', 'sat']));
    });
  });

  group('vm error displays', () {
    test('vm error displays', () {
      expect(const VmNoModel().toString(), contains('get-model'));
      expect(const VmUnmatchedPop().toString(), contains('pop'));
      expect(const VmLimitExceeded('x').toString(), contains('limit'));
    });
  });
}
