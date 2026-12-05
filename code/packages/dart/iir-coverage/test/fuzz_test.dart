/// Fuzz campaign for `coding_adventures_iir_coverage`, using the
/// in-lane `fuzz` package: hostile bytes decode into modules and
/// traces driving [buildReport], and the model asserts that valid
/// inputs yield deterministic law-abiding reports while invalid
/// inputs raise exactly [CoverageError]. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_coverage/iir_coverage.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

iir.SourceLoc _loc(Uint8List input, int k) {
  final b = _at(input, k);
  switch (b % 4) {
    case 0:
      return iir.SourceLoc(1 + b % 12, 1 + _at(input, k + 1) % 20);
    case 1:
      return iir.SourceLoc.synthetic;
    case 2:
      // Line 0 with a real column: NOT synthetic, kept as line 0.
      return iir.SourceLoc(0, 1 + b % 9);
    default:
      return iir.SourceLoc(1 + _at(input, k + 1) % 3, 1);
  }
}

iir.IIRModule _module(Uint8List input) {
  final module = iir.IIRModule(name: 'fuzz', language: 'test');
  final nFuncs = _at(input, 0) % 4;
  for (var f = 0; f < nFuncs; f++) {
    final nInstrs = _at(input, 1 + f) % 7;
    final locs = [
      for (var i = 0; i < nInstrs; i++) _loc(input, 8 + f * 16 + i * 2)
    ];
    // Occasionally drift the source map (invalid module).
    final drifted = _at(input, 5 + f) % 9 == 0 && locs.isNotEmpty;
    module.functions.add(iir.IIRFunction(
      name: 'f$f',
      params: [],
      returnType: 'any',
      instructions: [
        for (var i = 0; i < nInstrs; i++)
          iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any'),
      ],
      sourceMap: drifted ? locs.sublist(1) : locs,
    ));
  }
  return module;
}

ExecutionTrace _trace(Uint8List input, iir.IIRModule module) {
  final trace = ExecutionTrace();
  final nEntries = _at(input, 6) % 4;
  for (var e = 0; e < nEntries; e++) {
    final pick = _at(input, 40 + e * 8);
    // Sometimes name a ghost function (invalid trace).
    final name =
        pick % 7 == 0 ? 'ghost$e' : 'f${pick % (module.functions.length + 1)}';
    final ips = <int>{};
    final nIps = _at(input, 41 + e * 8) % 6;
    for (var i = 0; i < nIps; i++) {
      var ip = _at(input, 42 + e * 8 + i) % 9;
      // Sometimes go out of bounds or negative (invalid trace).
      if (_at(input, 50 + e + i) % 11 == 0) {
        ip = 50 + ip;
      } else if (_at(input, 60 + e + i) % 13 == 0) {
        ip = -1 - ip;
      }
      ips.add(ip);
    }
    trace[name] = ips;
  }
  return trace;
}

String _render(LineCoverageReport r) =>
    r.coveredLines.map((c) => '${c.file}|${c.line}|${c.iirHitCount}').join(';');

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 8) {
      return const OutcomePass();
    }
    final module = _module(input);
    final trace = _trace(input, module);
    cov.recordEdge(input[0] % 32);

    LineCoverageReport? a;
    Object? error;
    try {
      a = buildReport(module, trace, 'fuzz.twig');
    } catch (e) {
      error = e;
    }
    if (a == null) {
      // Invalid inputs raise exactly CoverageError, deterministically.
      if (error is! CoverageError) {
        return OutcomeCrash('wrong-error:${error.runtimeType}', ['error-type']);
      }
      try {
        buildReport(module, trace, 'fuzz.twig');
        return const OutcomeCrash('model-divergence', ['error-flaky']);
      } on CoverageError catch (e2) {
        if ('$e2' != '$error') {
          return const OutcomeCrash('model-divergence', ['error-flaky']);
        }
      }
      cov.recordEdge(70 + error.hashCode % 8);
      return const OutcomePass();
    }

    // Valid inputs: deterministic law-abiding reports.
    final b = buildReport(module, trace, 'fuzz.twig');
    cov.recordEdge(40 + a.totalLinesCovered() % 8);
    if (a != b || _render(a) != _render(b)) {
      return const OutcomeCrash('model-divergence', ['determinism']);
    }
    final cls = a.coveredLines;
    for (var i = 1; i < cls.length; i++) {
      if (cls[i - 1].line >= cls[i].line) {
        return const OutcomeCrash('model-divergence', ['sorted']);
      }
    }
    if (a.totalLinesCovered() != cls.length) {
      return const OutcomeCrash('model-divergence', ['counts']);
    }
    var sum = 0;
    for (final c in cls) {
      sum += c.iirHitCount;
      if (c.file != 'fuzz.twig' || c.iirHitCount <= 0) {
        return const OutcomeCrash('model-divergence', ['line-shape']);
      }
    }
    if (a.totalIirHits() != sum) {
      return const OutcomeCrash('model-divergence', ['hits']);
    }
    // Every covered line traces to a non-synthetic hit ip.
    final byName = {for (final f in module.functions) f.name: f};
    for (final c in cls) {
      var witnessed = false;
      for (final e in trace.entries) {
        final func = byName[e.key];
        if (func == null) {
          continue;
        }
        for (final ip in e.value) {
          if (ip < 0 || ip >= func.sourceMap.length) {
            continue;
          }
          final loc = func.sourceMap[ip];
          if (!loc.isSynthetic() && loc.line == c.line) {
            witnessed = true;
          }
        }
      }
      if (!witnessed) {
        return const OutcomeCrash('model-divergence', ['witness']);
      }
    }
    cov.recordEdge(50 + a.totalIirHits() % 8);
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
/// 639); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(639)),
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
