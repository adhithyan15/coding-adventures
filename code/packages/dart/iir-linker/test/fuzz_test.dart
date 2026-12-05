/// Fuzz campaign for `coding_adventures_iir_linker`, using the
/// in-lane `fuzz` package: hostile bytes decode into module sets
/// driving [link], and the model asserts that success yields
/// deterministic self-contained complete merges while failure
/// raises a deterministic non-empty [LinkErrors]. Fixed seed, so
/// the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_linker/iir_linker.dart';
import 'package:test/test.dart';

const _ops = [
  'call',
  'alloc_closure',
  'task_spawn',
  'group_spawn',
  'const',
  'add',
  'ret_void',
  'call_builtin',
  'global_load',
];
const _names = ['main', 'helper', 'add', 'f', 'g', 'ghost', ''];
const _mods = ['app', 'lib', 'math', 'app'];
const _types = ['i64', 'u8', 'f64', 'bool', 'void', 'any', 'bogus'];

int _at(Uint8List input, int k) => input[k % input.length];

iir.Operand _operand(Uint8List input, int k) {
  final b = _at(input, k);
  switch (b % 4) {
    case 0:
      return iir.OpVar(_names[b % _names.length]);
    case 1:
      return iir.OpStr('s${b % 3}');
    case 2:
      return iir.OpInt(b - 128);
    default:
      return iir.OpBool(b.isEven);
  }
}

iir.IIRInstr _instr(Uint8List input, int k) {
  final b = _at(input, k);
  return iir.IIRInstr(
    op: _ops[b % _ops.length],
    dest: b & 1 == 0 ? null : 'r${b % 3}',
    srcs: [
      for (var i = 0, n = _at(input, k + 1) % 3; i < n; i++)
        _operand(input, k + 2 + i),
    ],
    typeHint: _types[_at(input, k + 2) % _types.length],
  );
}

iir.IIRFunction _func(Uint8List input, int k) {
  final b = _at(input, k);
  return iir.IIRFunction(
    name: _names[b % _names.length],
    params: [
      for (var i = 0, n = b % 3; i < n; i++)
        ('p$i', _types[_at(input, k + 1 + i) % _types.length]),
    ],
    returnType: _types[_at(input, k + 2) % _types.length],
    instructions: [
      for (var i = 0, n = _at(input, k + 3) % 4; i < n; i++)
        _instr(input, k + 4 + i * 3),
    ],
  );
}

iir.IIRModule _module(Uint8List input, int k) {
  final b = _at(input, k);
  final m = iir.IIRModule(
      name: _mods[b % _mods.length], language: b & 1 == 0 ? 'twig' : 'nib');
  for (var i = 0, n = _at(input, k + 1) % 4; i < n; i++) {
    m.functions.add(_func(input, k + 8 + i * 12));
  }
  for (var i = 0, n = _at(input, k + 2) % 3; i < n; i++) {
    final e = iir.IIRExport(_names[_at(input, k + 40 + i) % _names.length]);
    m.exports.add(_at(input, k + 43 + i).isEven
        ? e.withAlias('pub${_at(input, k + 44 + i) % 3}')
        : e);
  }
  for (var i = 0, n = _at(input, k + 3) % 3; i < n; i++) {
    var imp = iir.IIRImport(
      _mods[_at(input, k + 50 + i) % _mods.length],
      _names[_at(input, k + 51 + i) % _names.length],
      _types[_at(input, k + 52 + i) % _types.length],
    );
    if (_at(input, k + 53 + i).isEven) {
      imp = imp.withLocalAlias('local$i');
    }
    if (_at(input, k + 54 + i) % 3 == 0) {
      imp = imp.withParams([
        for (var j = 0, m2 = _at(input, k + 55 + i) % 3; j < m2; j++)
          _types[_at(input, k + 56 + i + j) % _types.length],
      ]);
    }
    m.imports.add(imp);
  }
  m.entryPoint = b & 2 == 0 ? _names[_at(input, k + 4) % _names.length] : null;
  final c = _at(input, k + 5);
  m.strMaxBytes = c % 4 == 0 ? null : 16 * (1 + c % 8);
  return m;
}

String _renderModule(iir.IIRModule m) {
  final buf = StringBuffer('${m.name}|${m.language}|${m.entryPoint}|');
  for (final f in m.functions) {
    buf.write('${f.name}(');
    for (final i in f.instructions) {
      buf.write('${i.op}[');
      for (final s in i.srcs) {
        buf.write('$s,');
      }
      buf.write('];');
    }
    buf.write(')|');
  }
  return buf.toString();
}

String _renderErrors(List<LinkError> errs) =>
    errs.map((e) => e.toString()).join('\n');

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 8) {
      return const OutcomePass();
    }
    final modules = [
      for (var i = 0, n = _at(input, 0) % 4; i < n; i++)
        _module(input, 8 + i * 64),
    ];
    cov.recordEdge(input[0] % 32);

    Object? first;
    try {
      first = link(modules);
    } on LinkErrors catch (e) {
      first = e;
    }
    // Only LinkErrors escapes link().
    if (first is! iir.IIRModule && first is! LinkErrors) {
      return const OutcomeCrash('model-divergence', ['error-type']);
    }
    cov.recordEdge(40 + modules.length);

    if (first is LinkErrors) {
      if (first.errors.isEmpty) {
        return const OutcomeCrash('model-divergence', ['empty-errors']);
      }
      // Deterministic rerun with identical errors.
      try {
        link(modules);
        return const OutcomeCrash('model-divergence', ['error-flaky']);
      } on LinkErrors catch (e2) {
        if (_renderErrors(e2.errors) != _renderErrors(first.errors)) {
          return const OutcomeCrash('model-divergence', ['error-flaky']);
        }
      }
      for (final e in first.errors) {
        if (e.toString().isEmpty) {
          return const OutcomeCrash('model-divergence', ['error-display']);
        }
      }
      return const OutcomePass();
    }

    // Success: deterministic self-contained complete merge.
    final merged = first as iir.IIRModule;
    final again = link(modules);
    cov.recordEdge(50 + merged.functions.length % 8);
    if (_renderModule(again) != _renderModule(merged)) {
      return const OutcomeCrash('model-divergence', ['determinism']);
    }
    if (merged.imports.isNotEmpty || merged.exports.isNotEmpty) {
      return const OutcomeCrash('model-divergence', ['self-contained']);
    }
    final want =
        [for (final m in modules) m.functions.length].fold(0, (a, b) => a + b);
    if (merged.functions.length != want) {
      return const OutcomeCrash('model-divergence', ['completeness']);
    }
    final names = {for (final f in merged.functions) f.name};
    if (names.length != merged.functions.length) {
      return const OutcomeCrash('model-divergence', ['unique-names']);
    }
    if (merged.entryPoint != null &&
        merged.getFunction(merged.entryPoint!) == null) {
      return const OutcomeCrash('model-divergence', ['entry-resolves']);
    }
    // Relink is a fixed point.
    try {
      final relinked = link([merged]);
      if (_renderModule(relinked) != _renderModule(merged)) {
        return const OutcomeCrash('model-divergence', ['relink']);
      }
    } catch (_) {
      return const OutcomeCrash('model-divergence', ['relink-throws']);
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
/// 640); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 128,
          seed: seed ?? BigInt.from(640)),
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
