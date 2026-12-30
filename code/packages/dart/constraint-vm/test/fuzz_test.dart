/// Fuzz campaign for `coding_adventures_constraint_vm`, using
/// the in-lane `fuzz` package: hostile bytes decode into
/// instruction sequences driving [Vm.execute], and the model asserts
/// that only [VmError] ever escapes and that reruns agree exactly.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart'
    as ins;
import 'package:coding_adventures_constraint_vm/constraint_vm.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

const _names = ['x', 'y', 'p', 'q', 'zz', 'and', ''];

core.Predicate _buildPred(Uint8List input, int k, int depth) {
  core.Predicate atom(int b) {
    switch (b % 5) {
      case 0:
        return core.PBool(b & 1 == 1);
      case 1:
        return core.PVar(_names[b % _names.length]);
      case 2:
        return core.PInt(BigInt.from(b) - BigInt.from(128));
      case 3:
        return core.PInt(BigInt.from((b % 21) - 10));
      default:
        return core.PVar('v${b % 3}');
    }
  }

  final b = input[k % input.length];
  if (depth <= 0) {
    return atom(b);
  }
  switch (b % 8) {
    case 0:
      return atom(input[(k + 1) % input.length]);
    case 1:
      return core.PAnd([for (var i = 0; i < b % 3; i++) atom((b + i) & 0xff)]);
    case 2:
      return core.PNot(atom((b + 1) & 0xff));
    case 3:
      return core.PEq(atom(b), atom((b + 1) & 0xff));
    case 4:
      return core.PLe(atom(b), atom((b + 1) & 0xff));
    case 5:
      return core.PGe(atom(b), atom((b + 1) & 0xff));
    case 6:
      return core.PAdd([for (var i = 0; i < b % 3; i++) atom((b + i) & 0xff)]);
    default:
      return core.PMul(
        coef: BigInt.from((b % 7) - 3),
        term: atom((b + 1) & 0xff),
      );
  }
}

ins.ConstraintInstr _buildInstr(Uint8List input, int k) {
  final b = input[k % input.length];
  switch (b % 12) {
    case 0:
      return ins.DeclareVar(
        name: _names[(b >> 4) % _names.length],
        sort: b & 1 == 0 ? const core.SortInt() : const core.SortBool(),
      );
    case 1:
      return ins.Assert(pred: _buildPred(input, k + 1, 2));
    case 2:
      return const ins.CheckSat();
    case 3:
      return const ins.GetModel();
    case 4:
      return const ins.GetUnsatCore();
    case 5:
      return const ins.PushScope();
    case 6:
      return const ins.PopScope();
    case 7:
      return const ins.Reset();
    case 8:
      return ins.Echo(msg: 'm${b % 8}');
    case 9:
      return ins.SetLogic(
        logic: core.Logic.values[b % core.Logic.values.length],
      );
    case 10:
      return ins.DeclareFn(
        name: 'f${b % 4}',
        argSorts: [const core.SortInt()],
        retSort: const core.SortInt(),
      );
    default:
      return ins.SetOption(
        key: ':k${b % 4}',
        value: ins.OptionBool(b & 1 == 0),
      );
  }
}

String _summarize(VmOutput out) {
  final buf = StringBuffer();
  for (final r in out.satResults) {
    if (r.isSat()) {
      buf.write('S');
    } else if (r.isUnsat()) {
      buf.write('U');
    } else {
      buf.write('?${(r as Object).toString()}');
    }
  }
  buf.write('|${out.models.length}|${out.trace}|${out.instructionsExecuted}');
  return buf.toString();
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 2) {
      return const OutcomePass();
    }
    final n = 1 + input[0] % 12;
    final instrs = [for (var k = 0; k < n; k++) _buildInstr(input, k + 1)];
    cov.recordEdge(n);

    // Alternate checked and unchecked programs: the latter reach
    // VM-level errors (like UnmatchedPop) that validation forbids.
    ins.Program? program;
    try {
      program = input[1] & 1 == 0
          ? ins.Program(instrs)
          : ins.Program.unchecked(instrs);
    } on ins.ProgramError {
      cov.recordEdge(40);
      return const OutcomePass();
    }
    cov.recordEdge(41);

    Object? first;
    try {
      first = _summarize(Vm().execute(program));
    } on VmError catch (e) {
      first = e;
    }
    cov.recordEdge(42);
    Object? second;
    try {
      second = _summarize(Vm().execute(program));
    } on VmError catch (e) {
      second = e;
    }
    if (first != second) {
      return const OutcomeCrash('model-divergence', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
  Uint8List(0),
  Uint8List.fromList(List<int>.filled(16, 0x00)),
  Uint8List.fromList(List<int>.filled(32, 0xff)),
  Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 632); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
  _corpus,
  FuzzOptions(
    maxIterations: maxIterations,
    maxInputLen: 64,
    seed: seed ?? BigInt.from(632),
  ),
  _target,
);

void main() {
  group('fuzz campaign', () {
    test('bounded run: only vm errors, reruns agree', () {
      final report = runCampaign();
      expect(
        report.crashes,
        isEmpty,
        reason: report.crashes
            .map(
              (c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}',
            )
            .join('; '),
      );
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
