/// Fuzz campaign for `coding_adventures_iir_type_checker`, using
/// the in-lane `fuzz` package: hostile bytes decode into IIR
/// modules driving [checkModule]/[inferAndCheck], and the model
/// asserts totality (reports, never exceptions), determinism,
/// tier/fraction/measure agreement, summary counts, and inference
/// monotonicity. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
import 'package:test/test.dart';

const _ops = [
  'const',
  'add',
  'sub',
  'mul',
  'div',
  'mod',
  'and',
  'or',
  'xor',
  'shl',
  'shr',
  'cmp_eq',
  'cmp_ne',
  'cmp_lt',
  'cmp_le',
  'cmp_gt',
  'cmp_ge',
  'neg',
  'not',
  'load_reg',
  'store_reg',
  'jmp',
  'jmp_if_true',
  'jmp_if_false',
  'label',
  'ret_void',
  'ret',
  'call',
  'load_mem',
  'foo',
];

const _hints = [
  'any',
  'u8',
  'u16',
  'u32',
  'u64',
  'i8',
  'i16',
  'i32',
  'i64',
  'f32',
  'f64',
  'bool',
  'str',
  'void',
  'ref<Foo>',
  'ref<Bar<Baz>>',
  'integer',
  'bogus',
  '',
];

const _names = ['a', 'b', 'c', 'x', 'v0', 'ptr', 'L', 'cond', ''];

int _at(Uint8List input, int k) => input[k % input.length];

iir.Operand _operand(Uint8List input, int k) {
  final b = _at(input, k);
  switch (b % 7) {
    case 0:
      return iir.OpInt(b - 128);
    case 1:
      return iir.OpVar(_names[b % _names.length]);
    case 2:
      return iir.OpBool(b.isEven);
    case 3:
      return iir.OpFloat(b.toDouble() + 0.25);
    case 4:
      return iir.OpStr('s${b % 3}');
    case 5:
      return iir.OpBytes([b, (b * 7) & 0xff]);
    default:
      return iir.OpInt((b * b) % 1000);
  }
}

iir.IIRInstr _instr(Uint8List input, int k) {
  final b = _at(input, k);
  return iir.IIRInstr(
    op: _ops[b % _ops.length],
    dest: b & 1 == 0 ? null : _names[_at(input, k + 1) % _names.length],
    srcs: [
      for (var i = 0, n = _at(input, k + 2) % 4; i < n; i++)
        _operand(input, k + 3 + i),
    ],
    typeHint: _hints[_at(input, k + 3) % _hints.length],
  );
}

iir.IIRModule _module(Uint8List input) {
  final module = iir.IIRModule(name: 'fuzz', language: 'tetrad');
  final nFuncs = _at(input, 0) % 3;
  for (var f = 0; f < nFuncs; f++) {
    module.functions.add(
      iir.IIRFunction(
        name: 'f$f',
        params: [],
        returnType: 'void',
        instructions: [
          for (var i = 0, n = _at(input, 1 + f) % 6; i < n; i++)
            _instr(input, 8 + f * 24 + i * 5),
        ],
      ),
    );
  }
  return module;
}

String _render(TypeCheckReport r) =>
    '${r.tier}|${r.typedFraction}|${r.errors}|${r.warnings}|${r.inferredTypes}';

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 4) {
      return const OutcomePass();
    }
    final module = _module(input);
    cov.recordEdge(input[0] % 32);

    // checkModule is total and deterministic.
    final a = checkModule(module);
    final b = checkModule(module);
    cov.recordEdge(40 + a.errors.length % 8);
    if (_render(a) != _render(b)) {
      return const OutcomeCrash('model-divergence', ['determinism']);
    }

    // measureTier agrees with the report fraction.
    if (measureTier(module) != a.typedFraction) {
      return const OutcomeCrash('model-divergence', ['measure']);
    }

    // Tier matches fraction; summary carries the counts; no warnings.
    if (a.tier != TypingTier.fromFraction(a.typedFraction)) {
      return const OutcomeCrash('model-divergence', ['tier']);
    }
    final s = a.summary();
    if (!s.contains('errors=${a.errors.length}') ||
        !s.contains('warnings=${a.warnings.length}') ||
        !s.contains('inferred=${a.inferredTypes.length}') ||
        a.toString() != s ||
        a.warnings.isNotEmpty ||
        a.inferredTypes.isNotEmpty) {
      return const OutcomeCrash('model-divergence', ['summary']);
    }
    cov.recordEdge(50 + s.length % 8);

    // Inference is monotone and idempotent; inferred entries attach.
    final before = a.typedFraction;
    final inferred = inferTypesMut(module);
    final after = checkModule(module).typedFraction;
    if (after < before) {
      return const OutcomeCrash('model-divergence', ['monotone']);
    }
    if (inferTypesMut(module).isNotEmpty) {
      return const OutcomeCrash('model-divergence', ['idempotent']);
    }
    cov.recordEdge(60 + inferred.length % 8);
    // Each function is at a fixed point, so re-running inference on
    // any single function in isolation finds nothing new.
    for (final f in module.functions) {
      final solo = iir.IIRModule(name: 'solo', language: 'tetrad')
        ..functions.add(
          iir.IIRFunction(
            name: f.name,
            params: [],
            returnType: 'void',
            instructions: [
              for (final i in f.instructions)
                iir.IIRInstr(
                  op: i.op,
                  dest: i.dest,
                  srcs: i.srcs,
                  typeHint: i.typeHint,
                ),
            ],
          ),
        );
      // Rebuild pre-inference hints is impossible post-hoc; instead
      // check the solo module infers nothing further (fixed point).
      if (inferTypesMut(solo).isNotEmpty) {
        return const OutcomeCrash('model-divergence', ['fixedpoint']);
      }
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
/// 637); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
        maxIterations: maxIterations,
        maxInputLen: 64,
        seed: seed ?? BigInt.from(637),
      ),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, consistent', () {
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
