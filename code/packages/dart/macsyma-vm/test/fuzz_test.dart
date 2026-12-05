/// Fuzz campaign for `coding_adventures_macsyma_vm`, using the
/// in-lane `fuzz` package: hostile bytes build IIR module soup
/// (valid instructions mixed with every mutant shape), and the
/// model asserts totality (only [VmError] escapes) and determinism.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_macsyma_vm/macsyma_vm.dart';
import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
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

/// Build hostile module soup from [input] at offset [k].
(IIRModule, int) _module(Uint8List input, int k) {
  final instrs = <IIRInstr>[];
  final defined = <String>[];
  var j = k;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  final nInstr = 1 + b() % 6;
  for (var t = 0; t < nInstr; t++) {
    final kind = b() % 6;
    final dest = 'd$t';
    if (kind == 0) {
      // Const int: in-range, zero, or out-of-range mutant.
      final pick = b() % 4;
      final value = switch (pick) {
        0 => b() - b(),
        1 => 0,
        2 => minImmediateInt - 1 - b(),
        _ => maxImmediateInt + 1 + b(),
      };
      final hint = switch (b() % 4) {
        0 => 'i64',
        1 => 'ref<LispyPair>',
        2 => 'symbol',
        _ => 'any',
      };
      instrs.add(IIRInstr(
          op: 'const', dest: dest, srcs: [OpInt(value)], typeHint: hint));
      defined.add(dest);
    } else if (kind == 1) {
      // Const symbol.
      instrs.add(IIRInstr(
          op: 'const',
          dest: dest,
          srcs: [OpVar('s${b()}')],
          typeHint: 'symbol'));
      defined.add(dest);
    } else if (kind == 2) {
      // Const mutant.
      final which = b() % 6;
      final Operand? op = switch (which) {
        0 => OpBool(b().isEven),
        1 => OpFloat(b().toDouble()),
        2 => OpStr('s${b()}'),
        3 => OpBytes([b(), b()]),
        _ => null,
      };
      final withDest = b().isEven;
      instrs.add(IIRInstr(
          op: 'const',
          dest: withDest ? dest : null,
          srcs: [if (op != null) op],
          typeHint: 'any'));
      if (withDest) {
        defined.add(dest);
      }
    } else if (kind == 3) {
      // Call: valid names plus unknown ones; args mix defined and
      // undefined registers with immediates.
      const names = ['+', '-', '*', '/', 'cons', 'car', 'cdr', 'nope'];
      final name = names[b() % names.length];
      final args = <Operand>[];
      final nArgs = b() % 3;
      for (var a = 0; a < nArgs; a++) {
        final pick = b() % 4;
        if (pick == 0 && defined.isNotEmpty) {
          args.add(OpVar(defined[b() % defined.length]));
        } else if (pick == 1) {
          args.add(OpVar('zz${b()}'));
        } else if (pick == 2) {
          args.add(OpInt(b() - b()));
        } else {
          args.add(OpBool(b().isEven));
        }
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
    } else if (kind == 4) {
      // Call mutant: bad name position or empty srcs.
      final which = b() % 3;
      final srcs = switch (which) {
        0 => <Operand>[OpInt(b())],
        1 => <Operand>[],
        _ => <Operand>[OpStr('s${b()}')],
      };
      instrs.add(IIRInstr(
          op: 'call_builtin', dest: dest, srcs: srcs, typeHint: 'any'));
      defined.add(dest);
    } else {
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
    }
  }

  final main = IIRFunction(
      name: 'main', params: [], returnType: 'any', instructions: instrs);
  final m = IIRModule(name: 'fz', language: 'macsyma');
  m.functions.add(main);
  final ep = b() % 8;
  m.entryPoint = ep == 0 ? null : (ep == 1 ? 'nope' : 'main');
  final budget = b() % 6 == 0 ? b() % 5 : defaultInstructionBudget;
  return (m, budget);
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  try {
    final (m, budget) = _module(input, 0);
    cov.recordEdge(40 + m.functions.single.instructions.length);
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
/// 646); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(648)),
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
