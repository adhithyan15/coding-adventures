/// Fuzz campaign for `coding_adventures_mccarthy_lisp_vm`, using
/// the in-lane `fuzz` package: hostile bytes build IIR module soup
/// (valid instructions mixed with every mutant shape, across one
/// or two functions with calls, jumps, and closures), and the
/// model asserts totality (only [VmError] escapes) and
/// determinism. Fixed seed, so the campaign reproduces exactly.
///
/// Budgets stay small: generated jumps can loop, so every run is
/// capped well below [defaultInstructionBudget].
library;

import 'dart:typed_data';

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:coding_adventures_mccarthy_lisp_vm/mccarthy_lisp_vm.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

String _norm(String s) =>
    s.replaceAll(RegExp('<heap@0x[0-9a-fA-F]+>'), '<heap>');

/// Structural key for a value: immediates by content, heap objects
/// by shape (fresh allocations differ in address run to run, so raw
/// bits are not comparable across runs).
String _shape(LispyValue v, [int depth = 0]) {
  if (depth > 24) {
    return '(truncated)';
  }
  if (v.isInt()) {
    return 'i:${v.asInt()}';
  }
  if (v.isNil()) {
    return 'nil';
  }
  if (v.isTrue()) {
    return '#t';
  }
  if (v.isFalse()) {
    return '#f';
  }
  if (v.isSymbol()) {
    return 'sym#${nameOf(v.asSymbol()!)}';
  }
  if (isCons(v)) {
    return '(${_shape(car(v)!, depth + 1)} . ${_shape(cdr(v)!, depth + 1)})';
  }
  if (isString(v)) {
    return 'str#${stringBytes(v)!.length}';
  }
  if (isClosure(v)) {
    return 'clo';
  }
  return 'heap';
}

String _outcome(IIRModule m, int budget) {
  try {
    return 'ok:${_shape(runWithBudget(m, budget))}';
  } on VmError catch (e) {
    return _norm('err:$e');
  }
}

/// Build hostile module soup from [input] at offset [k]: one or two
/// functions with calls, jumps, closures, and mutants.
(IIRModule, int) _module(Uint8List input, int k) {
  var j = k;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  Operand genOperand(List<String> defined) {
    final pick = b() % 6;
    if (pick == 0 && defined.isNotEmpty) {
      return OpVar(defined[b() % defined.length]);
    } else if (pick == 1) {
      return OpVar('zz${b()}');
    } else if (pick == 2) {
      return OpInt(b() - b());
    } else if (pick == 3) {
      return OpBool(b().isEven);
    } else if (pick == 4) {
      return OpVar('s${b()}');
    } else {
      return OpStr('s${b()}');
    }
  }

  List<IIRInstr> genBody(
      List<String> defined, List<String> labels, String prefix) {
    final instrs = <IIRInstr>[];
    final nInstr = 1 + b() % 6;
    const builtins = ['cons', 'car', 'cdr', 'pair?', 'not', 'equal?', 'nope'];
    for (var t = 0; t < nInstr; t++) {
      final kind = b() % 10;
      final dest = '$prefix$t';
      if (kind == 0) {
        // Const int/bool/symbol/nil, or a mutant.
        final pick = b() % 6;
        final Operand op;
        final String hint;
        if (pick == 0) {
          op = OpInt(b() - b());
          hint = 'i64';
        } else if (pick == 1) {
          op = const OpInt(0);
          hint = b().isEven ? 'ref<LispyPair>' : 'i64';
        } else if (pick == 2) {
          op = OpVar('s${b()}');
          hint = 'symbol';
        } else if (pick == 3) {
          op = OpBool(b().isEven);
          hint = 'bool';
        } else if (pick == 4) {
          op = OpFloat(b().toDouble());
          hint = 'any';
        } else {
          op = OpStr('s${b()}');
          hint = 'any';
        }
        final withDest = b() % 8 != 0;
        instrs.add(IIRInstr(
            op: 'const',
            dest: withDest ? dest : null,
            srcs: [op],
            typeHint: hint));
        if (withDest) {
          defined.add(dest);
        }
      } else if (kind == 1) {
        // Call builtin.
        final name = builtins[b() % builtins.length];
        final args = <Operand>[];
        final nArgs = b() % 3;
        for (var a = 0; a < nArgs; a++) {
          args.add(genOperand(defined));
        }
        final withDest = b() % 8 != 0;
        instrs.add(IIRInstr(
            op: 'call_builtin',
            dest: withDest ? dest : null,
            srcs: [OpVar(name), ...args],
            typeHint: 'any'));
        if (withDest) {
          defined.add(dest);
        }
      } else if (kind == 2) {
        // mov.
        final withDest = b() % 8 != 0;
        instrs.add(IIRInstr(
            op: 'mov',
            dest: withDest ? dest : null,
            srcs: b() % 8 == 0 ? [] : [genOperand(defined)],
            typeHint: 'any'));
        if (withDest) {
          defined.add(dest);
        }
      } else if (kind == 3) {
        // jmp.
        final target = labels.isNotEmpty && b().isEven
            ? labels[b() % labels.length]
            : 'zz';
        instrs
            .add(IIRInstr(op: 'jmp', srcs: [OpVar(target)], typeHint: 'void'));
      } else if (kind == 4) {
        // jmp_if_false.
        final target = labels.isNotEmpty && b().isEven
            ? labels[b() % labels.length]
            : 'zz';
        final shape = b() % 4;
        final srcs = switch (shape) {
          0 => [genOperand(defined), OpVar(target)],
          1 => <Operand>[],
          2 => [genOperand(defined)],
          _ => [genOperand(defined), OpInt(b())],
        };
        instrs.add(IIRInstr(op: 'jmp_if_false', srcs: srcs, typeHint: 'void'));
      } else if (kind == 5) {
        // label.
        final name = 'L${b() % 3}';
        if (!labels.contains(name)) {
          labels.add(name);
        }
        instrs.add(IIRInstr(
            op: 'label',
            srcs: b() % 8 == 0 ? [] : [OpVar(name)],
            typeHint: 'void'));
      } else if (kind == 6) {
        // call a user function (main or help, defined or not).
        final callee = ['main', 'help', 'ghost'][b() % 3];
        final args = <Operand>[];
        final nArgs = b() % 3;
        for (var a = 0; a < nArgs; a++) {
          args.add(genOperand(defined));
        }
        final withDest = b() % 8 != 0;
        instrs.add(IIRInstr(
            op: 'call',
            dest: withDest ? dest : null,
            srcs: [OpVar(callee), ...args],
            typeHint: 'any'));
        if (withDest) {
          defined.add(dest);
        }
      } else if (kind == 7) {
        // apply.
        final args = <Operand>[];
        final nArgs = b() % 3;
        for (var a = 0; a < nArgs; a++) {
          args.add(genOperand(defined));
        }
        final withDest = b() % 8 != 0;
        final srcs = b() % 8 == 0
            ? <Operand>[]
            : <Operand>[genOperand(defined), ...args];
        instrs.add(IIRInstr(
            op: 'apply',
            dest: withDest ? dest : null,
            srcs: srcs,
            typeHint: 'any'));
        if (withDest) {
          defined.add(dest);
        }
      } else if (kind == 8) {
        // Ret: defined, undefined, immediate, or empty.
        final which = b() % 4;
        final srcs = switch (which) {
          0 when defined.isNotEmpty => <Operand>[
              OpVar(defined[b() % defined.length])
            ],
          1 => <Operand>[OpVar('zz${b()}')],
          2 => <Operand>[OpInt(b() - b())],
          _ => <Operand>[],
        };
        instrs.add(IIRInstr(op: 'ret', srcs: srcs, typeHint: 'any'));
      } else {
        // Unknown opcode.
        instrs
            .add(IIRInstr(op: 'frobnicate', srcs: const [], typeHint: 'void'));
      }
    }
    return instrs;
  }

  final m = IIRModule(name: 'fz', language: 'mccarthy-lisp');
  if (b() % 2 == 0) {
    // A helper with 0-2 params.
    final nParams = b() % 3;
    final params = [for (var i = 0; i < nParams; i++) ('p$i', 'any')];
    final defined = [for (var i = 0; i < nParams; i++) 'p$i'];
    m.functions.add(IIRFunction(
        name: 'help',
        params: params,
        returnType: 'any',
        instructions: genBody(defined, [], 'h')));
  }
  m.functions.add(IIRFunction(
      name: 'main',
      params: [],
      returnType: 'any',
      instructions: genBody([], [], 'd')));
  final ep = b() % 8;
  m.entryPoint = ep == 0 ? null : (ep == 1 ? 'nope' : 'main');
  final budget = 20 + b() % 200;
  return (m, budget);
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  try {
    final (m, budget) = _module(input, 0);
    cov.recordEdge(
        40 + m.functions.length * 8 + m.functions.first.instructions.length);
    final r1 = _outcome(m, budget);
    cov.recordEdge(60 + r1.length % 32);
    final r2 = _outcome(m, budget);
    if (r1 != r2) {
      return OutcomeCrash('nondeterministic', ['run', r1, r2]);
    }
    return const OutcomePass();
  } on VmError {
    // Unreachable: _outcome catches every VmError already; a throw
    // here means the model itself diverged.
    return const OutcomeCrash('model-divergence', ['vm-error-escape']);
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
/// 659); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(659)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, consistent', () {
      final report = runCampaign();
      expect(report.crashes, isEmpty,
          reason: report.crashes
              .map((c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}')
              .join('; '));
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
