/// Property tests for `coding_adventures_constraint_vm`, using
/// the in-lane `pbt` package: execution determinism, answer
/// accounting, and trace fidelity — all with fixed seeds.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart'
    as ins;
import 'package:coding_adventures_constraint_vm/constraint_vm.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

bool _outputsEqual(VmOutput a, VmOutput b) {
  if (a.satResults.length != b.satResults.length ||
      a.models.length != b.models.length ||
      a.trace.length != b.trace.length ||
      a.instructionsExecuted != b.instructionsExecuted) {
    return false;
  }
  for (var i = 0; i < a.satResults.length; i++) {
    if (a.satResults[i] != b.satResults[i]) {
      return false;
    }
  }
  for (var i = 0; i < a.models.length; i++) {
    if (a.models[i] != b.models[i]) {
      return false;
    }
  }
  for (var i = 0; i < a.trace.length; i++) {
    if (a.trace[i] != b.trace[i]) {
      return false;
    }
  }
  return true;
}

Gen<core.Predicate> _pred(int depth) {
  Gen<core.Predicate> atom() => Gen.oneOf([
        Gen.boolean().map(core.PBool.new),
        Gen.constant(core.PVar('x')),
        Gen.constant(core.PVar('p')),
        Gen.integer(BigInt.zero, BigInt.from(20)).map(core.PInt.new),
      ]);
  if (depth <= 0) {
    return atom();
  }
  final sub = _pred(depth - 1);
  return Gen.oneOf([
    atom(),
    Gen.list(0, 2, sub).map(core.PAnd.new),
    Gen.list(0, 2, sub).map(core.POr.new),
    sub.map(core.PNot.new),
    Gen.tuple2(sub, sub).map((t) => core.PEq(t.$1, t.$2)),
    Gen.tuple2(sub, sub).map((t) => core.PLe(t.$1, t.$2)),
    Gen.tuple2(sub, sub).map((t) => core.PGe(t.$1, t.$2)),
  ]);
}

Gen<ins.ConstraintInstr> _instr() => Gen.oneOf([
      Gen.constant(ins.DeclareVar(name: 'x', sort: const core.SortInt())),
      Gen.constant(ins.DeclareVar(name: 'p', sort: const core.SortBool())),
      _pred(2).map((p) => ins.Assert(pred: p)),
      Gen.constant(const ins.CheckSat()),
      Gen.constant(const ins.GetModel()),
      Gen.constant(const ins.GetUnsatCore()),
      Gen.constant(const ins.PushScope()),
      Gen.constant(const ins.PopScope()),
      Gen.constant(const ins.Reset()),
      Gen.integer(BigInt.zero, BigInt.from(20))
          .map((i) => ins.Echo(msg: 'm${i.toInt()}')),
    ]);

/// Run [program] twice on fresh VMs; both runs must agree exactly
/// (same output, or the same thrown [VmError]).
bool _runsAgree(ins.Program program) {
  Object? first;
  try {
    first = Vm().execute(program);
  } on VmError catch (e) {
    first = e;
  }
  Object? second;
  try {
    second = Vm().execute(program);
  } on VmError catch (e) {
    second = e;
  }
  if (first is VmOutput && second is VmOutput) {
    return _outputsEqual(first, second);
  }
  return first == second;
}

void main() {
  group('properties', () {
    test('execute is deterministic', () {
      final gen = Gen.list(0, 10, _instr());
      _check(
        'determinism',
        checkProperty<List<ins.ConstraintInstr>>(
          BigInt.from(3201),
          PbtOptions(numTests: 200, seed: BigInt.from(3201)),
          (rng) => gen.sample(rng),
          (instrs) {
            ins.Program program;
            try {
              program = ins.Program(instrs);
            } on ins.ProgramError {
              return true;
            }
            try {
              return _runsAgree(program);
            } catch (_) {
              return false; // only VmError may escape
            }
          },
        ),
      );
    });

    test('answers match check sat count', () {
      final gen = Gen.list(0, 10, _instr());
      _check(
        'answer accounting',
        checkProperty<List<ins.ConstraintInstr>>(
          BigInt.from(3202),
          PbtOptions(numTests: 200, seed: BigInt.from(3202)),
          (rng) => gen.sample(rng),
          (instrs) {
            ins.Program program;
            try {
              program = ins.Program(instrs);
            } on ins.ProgramError {
              return true;
            }
            VmOutput out;
            try {
              out = Vm().execute(program);
            } on VmError {
              return true; // errors abort the run; nothing to count
            } catch (_) {
              return false;
            }
            final checks = instrs.where((i) => i is ins.CheckSat).length;
            return out.satResults.length == checks &&
                out.instructionsExecuted == instrs.length;
          },
        ),
      );
    });

    test('trace matches echo messages', () {
      final gen = Gen.list(0, 10, _instr());
      _check(
        'trace fidelity',
        checkProperty<List<ins.ConstraintInstr>>(
          BigInt.from(3203),
          PbtOptions(numTests: 200, seed: BigInt.from(3203)),
          (rng) => gen.sample(rng),
          (instrs) {
            ins.Program program;
            try {
              program = ins.Program(instrs);
            } on ins.ProgramError {
              return true;
            }
            VmOutput out;
            try {
              out = Vm().execute(program);
            } on VmError {
              // Errors abort the run: the trace holds exactly the
              // echoes before the failing instruction.
              return true;
            } catch (_) {
              return false;
            }
            final msgs = [
              for (final i in instrs)
                if (i is ins.Echo) i.msg
            ];
            if (out.trace.length != msgs.length) {
              return false;
            }
            for (var i = 0; i < msgs.length; i++) {
              if (out.trace[i] != msgs[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
