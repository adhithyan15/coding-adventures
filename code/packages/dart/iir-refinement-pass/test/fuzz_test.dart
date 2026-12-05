/// Fuzz campaign for `coding_adventures_iir_refinement_pass`,
/// using the in-lane `fuzz` package: hostile bytes decode into
/// IIR modules driving [checkModule], and the model asserts
/// totality (errors, never exceptions), determinism, the
/// lenient-subset-of-strict law, and error-shape invariants.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_refinement_pass/iir_refinement_pass.dart';
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:test/test.dart';

const _names = ['x', 'y', 'v0', 'v1', 'arg', 'unknown', ''];

int _at(Uint8List input, int k) => input[k % input.length];

BigInt _int(int b) {
  switch (b % 6) {
    case 0:
      return BigInt.from(b) - BigInt.from(128);
    case 1:
      return BigInt.from((b % 21) - 10);
    case 2:
      return BigInt.from(b) * BigInt.from(b);
    case 3:
      return BigInt.from(-b) * BigInt.from(b);
    case 4:
      return BigInt.from(0x7fffffffffffffff);
    default:
      return BigInt.from(-0x8000000000000000);
  }
}

rlt.Predicate _pred(Uint8List input, int k, int depth) {
  final b = _at(input, k);
  switch (b % (depth > 0 ? 5 : 3)) {
    case 0:
      return rlt.Range(
          lo: b & 1 == 0 ? null : _int(b),
          hi: b & 2 == 0 ? null : _int(_at(input, k + 1)),
          inclusiveHi: b & 4 == 0);
    case 1:
      return rlt.Membership(values: [
        for (var i = 0, n = b % 4; i < n; i++) _int(_at(input, k + 1 + i))
      ]);
    case 2:
      return rlt.Opaque(display: 'opaque${b % 3}');
    case 3:
      return rlt.And([
        for (var i = 0, n = b % 3; i < n; i++)
          _pred(input, k + 1 + i * 3, depth - 1)
      ]);
    default:
      return rlt.Or([
        for (var i = 0, n = b % 3; i < n; i++)
          _pred(input, k + 1 + i * 3, depth - 1)
      ]);
  }
}

rlt.RefinedType _refined(Uint8List input, int k) {
  final b = _at(input, k);
  final rlt.Kind kind;
  switch (b % 4) {
    case 0:
      kind = const rlt.KindInt();
    case 1:
      kind = const rlt.KindU8();
    case 2:
      kind = const rlt.KindBool();
    default:
      kind = rlt.KindClassId('C${b % 2}');
  }
  if (b & 8 == 0) {
    return rlt.RefinedType.unrefined(kind);
  }
  return rlt.RefinedType.refined(kind, _pred(input, k + 1, 2));
}

iir.Operand _operand(Uint8List input, int k) {
  final b = _at(input, k);
  switch (b % 5) {
    case 0:
      return iir.OpInt(_int(b).toInt());
    case 1:
      return iir.OpVar(_names[b % _names.length]);
    case 2:
      return iir.OpBool(b.isEven);
    case 3:
      return iir.OpStr('s${b % 3}');
    default:
      return iir.OpFloat(b.toDouble());
  }
}

iir.IIRInstr _instr(Uint8List input, int k) {
  final b = _at(input, k);
  switch (b % 5) {
    case 0:
      return iir.IIRInstr(
          op: 'const',
          dest: b & 1 == 0 ? null : _names[b % _names.length],
          srcs: [
            if (b & 2 == 0) _operand(input, k + 1),
            if (b & 4 == 0) _operand(input, k + 2),
          ],
          typeHint: 'i64');
    case 1:
      return iir.IIRInstr(
          op: 'call',
          dest: 'r',
          srcs: [
            if (b & 1 == 0) _operand(input, k + 1),
            for (var i = 0, n = b % 4; i < n; i++) _operand(input, k + 2 + i),
          ],
          typeHint: 'i64');
    case 2:
      return iir.IIRInstr(
          op: 'ret',
          srcs: [
            if (b & 1 == 0) _operand(input, k + 1),
          ],
          typeHint: 'i64');
    case 3:
      return iir.IIRInstr(
          op: _names[b % _names.length].isEmpty ? 'add' : 'mul',
          dest: 'r',
          srcs: [_operand(input, k + 1), _operand(input, k + 2)],
          typeHint: 'i64');
    default:
      // A bare `ret`/`call` mnemonic with hostile operand lists.
      return iir.IIRInstr(
          op: b.isEven ? 'ret' : 'call',
          srcs: [for (var i = 0, n = b % 3; i < n; i++) _operand(input, k + i)],
          typeHint: 'i64');
  }
}

iir.IIRModule _module(Uint8List input) {
  int at(int k) => _at(input, k);
  final module = iir.IIRModule(name: 'fuzz.twig', language: 'twig');
  final nFuncs = 1 + at(0) % 3;
  for (var f = 0; f < nFuncs; f++) {
    final nParams = at(1 + f) % 3;
    module.functions.add(iir.IIRFunction(
      name: f == 0 ? 'callee' : 'f$f',
      params: [for (var i = 0; i < nParams; i++) ('p$i', 'i64')],
      returnType: 'i64',
      paramRefinements: [
        for (var i = 0; i < nParams; i++)
          if (at(10 + f * 4 + i) & 1 == 0) _refined(input, 20 + f * 8 + i),
      ],
      returnRefinement: at(2 + f) & 1 == 0 ? _refined(input, 30 + f * 8) : null,
      instructions: [
        for (var i = 0, n = at(3 + f) % 5; i < n; i++)
          _instr(input, 40 + f * 16 + i * 4),
      ],
    ));
  }
  return module;
}

String _render(RefinementError e) =>
    '${e.function}|${e.site}|${e.counterExample}|${e.description}';

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 4) {
      return const OutcomePass();
    }
    final module = _module(input);
    cov.recordEdge(input[0] % 32);
    final names = {for (final f in module.functions) f.name};

    // checkModule is total and deterministic in both modes.
    final lenient = checkModule(module, RefinementMode.Lenient);
    final strict = checkModule(module, RefinementMode.Strict);
    final again = checkModule(module, RefinementMode.Strict);
    cov.recordEdge(40 + lenient.length % 8);
    cov.recordEdge(50 + strict.length % 8);
    if (strict.length != again.length) {
      return const OutcomeCrash('model-divergence', ['determinism']);
    }
    for (var i = 0; i < strict.length; i++) {
      if (_render(strict[i]) != _render(again[i])) {
        return const OutcomeCrash('model-divergence', ['determinism']);
      }
    }

    // Lenient errors are a subsequence of strict errors.
    var j = 0;
    for (final e in lenient) {
      var found = false;
      while (j < strict.length) {
        if (_render(strict[j]) == _render(e)) {
          found = true;
          j++;
          break;
        }
        j++;
      }
      if (!found) {
        return const OutcomeCrash('model-divergence', ['mode-subset']);
      }
    }

    // Error-shape invariants over both runs.
    for (final e in [...lenient, ...strict]) {
      if (!names.contains(e.function)) {
        return const OutcomeCrash('model-divergence', ['error-function']);
      }
      if (e.site.isEmpty || e.description.isEmpty) {
        return const OutcomeCrash('model-divergence', ['error-shape']);
      }
      if (e.site.contains('UNKNOWN in strict mode') &&
          e.counterExample != BigInt.zero) {
        return const OutcomeCrash('model-divergence', ['strict-unknown-zero']);
      }
      // Rendering never throws and always carries the code.
      if (!e.toString().contains('E0042')) {
        return const OutcomeCrash('model-divergence', ['error-display']);
      }
    }

    // ConstMap determinism over the first function.
    final c1 = buildConstMap(module.functions.first);
    final c2 = buildConstMap(module.functions.first);
    if (c1.length != c2.length) {
      return const OutcomeCrash('model-divergence', ['constmap']);
    }
    for (final k in c1.keys) {
      if (c1[k] != c2[k]) {
        return const OutcomeCrash('model-divergence', ['constmap']);
      }
    }
    cov.recordEdge(60 + c1.length % 8);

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
/// 636); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 64,
          seed: seed ?? BigInt.from(636)),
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
