/// Fuzz campaign for `coding_adventures_typing_spectrum`, using
/// the in-lane `fuzz` package: hostile bytes decode into modules,
/// tiers, and frontend types driving [advise], the threshold and
/// mode tables, and [mapFrontendType], and the model asserts
/// totality, determinism, and agreement laws. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
import 'package:coding_adventures_typing_spectrum/typing_spectrum.dart';
import 'package:test/test.dart';

const _hints = ['any', 'i64', 'u8', 'f64', 'bool', 'void', 'bogus'];
const _types = [
  'int',
  'Integer',
  'number',
  'bigint',
  'Widget',
  'i64',
  'any',
  '',
  'long long',
  'None',
  'T::Boolean',
  '(...args: any[]) => any',
];
const _langs = [
  'twig',
  'TWIG',
  'typescript',
  'ts',
  'ruby',
  'sorbet',
  'hack',
  'php',
  'python',
  'mypy',
  'rust',
  'c',
  'brainfuck',
  '',
];

int _at(Uint8List input, int k) => input[k % input.length];

double _frac(int b) {
  switch (b % 6) {
    case 0:
      return (b % 101) / 100;
    case 1:
      return 0.69999999;
    case 2:
      return 0.70000001;
    case 3:
      return double.nan;
    case 4:
      return b.isEven ? double.infinity : double.negativeInfinity;
    default:
      return (b - 128) / 64;
  }
}

TypingTier _tier(int b, double f) {
  switch (b % 3) {
    case 0:
      return const Untyped();
    case 1:
      return const FullyTyped();
    default:
      return Partial(f);
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 8) {
      return const OutcomePass();
    }
    cov.recordEdge(input[0] % 32);

    // Hostile tiers through the threshold + mode tables.
    for (var i = 0, n = 1 + _at(input, 0) % 4; i < n; i++) {
      final tier = _tier(_at(input, 1 + i), _frac(_at(input, 5 + i)));
      final t1 = JitPromotionThreshold.forTier(tier);
      final t2 = JitPromotionThreshold.forTier(tier);
      if (t1 != t2 || t1.callCount < 0 || t1.callCount > 100) {
        return const OutcomeCrash('model-divergence', ['threshold']);
      }
      cov.recordEdge(40 + t1.callCount % 16);
      final m1 = CompilationMode.recommendedFor(tier);
      final m2 = CompilationMode.recommendedFor(tier);
      if (m1 != m2 || m1 == CompilationMode.TreeWalking) {
        return const OutcomeCrash('model-divergence', ['mode']);
      }
    }

    // Hostile frontend types through the mapping table.
    for (var i = 0, n = 1 + _at(input, 1) % 4; i < n; i++) {
      final t = _types[_at(input, 10 + i) % _types.length];
      final lang = _langs[_at(input, 20 + i) % _langs.length];
      final mapped = mapFrontendType(t, lang);
      cov.recordEdge(50 + (mapped == null ? 0 : 1 + mapped.length % 8));
      if (mapped != null && !isCanonical(mapped)) {
        return const OutcomeCrash('model-divergence', ['canonical-out']);
      }
      if (isCanonical(t) && mapped != t) {
        return const OutcomeCrash('model-divergence', ['passthrough']);
      }
      if (mapFrontendType(t, lang) != mapped) {
        return const OutcomeCrash('model-divergence', ['map-determinism']);
      }
    }

    // Hostile module through advise.
    final module = iir.IIRModule(name: 'fuzz', language: 'twig');
    final nFuncs = _at(input, 2) % 3;
    for (var f = 0; f < nFuncs; f++) {
      module.functions.add(
        iir.IIRFunction(
          name: 'f$f',
          params: [],
          returnType: 'void',
          instructions: [
            for (var i = 0, n = _at(input, 3 + f) % 5; i < n; i++)
              iir.IIRInstr(
                op: _at(input, 30 + f * 8 + i).isEven ? 'const' : 'add',
                dest: _at(input, 31 + f * 8 + i).isEven ? null : 'v$i',
                srcs: [iir.OpInt(i)],
                typeHint: _hints[_at(input, 32 + f * 8 + i) % _hints.length],
              ),
          ],
        ),
      );
    }
    // Sometimes run inference first (the documented pipeline).
    if (_at(input, 4).isEven) {
      inferAndCheck(module);
    }
    final a = advise(module);
    final b = advise(module);
    cov.recordEdge(60 + a.functions.length % 8);
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['advise-determinism']);
    }
    if (a.moduleName != module.name ||
        a.functions.length != module.functions.length) {
      return const OutcomeCrash('model-divergence', ['advise-shape']);
    }
    if (a.recommendedMode != CompilationMode.recommendedFor(a.moduleTier)) {
      return const OutcomeCrash('model-divergence', ['advise-mode']);
    }
    if (!a.summary().contains(module.name)) {
      return const OutcomeCrash('model-divergence', ['summary']);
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
/// 643); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
  _corpus,
  FuzzOptions(
    maxIterations: maxIterations,
    maxInputLen: 96,
    seed: seed ?? BigInt.from(643),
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
