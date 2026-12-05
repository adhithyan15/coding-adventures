/// Fuzz campaign for `coding_adventures_iir_coverage_json`,
/// using the in-lane `fuzz` package: hostile bytes decode into
/// modules, traces, and paths driving [toJson], and the model
/// asserts determinism, schema validity via a real JSON parse,
/// compactness, path round-trips, and zero literal control bytes
/// in the output. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_coverage/iir_coverage.dart';
import 'package:coding_adventures_iir_coverage_json/iir_coverage_json.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

String _pathScalar(int b) {
  switch (b % 12) {
    case 0:
      return '"';
    case 1:
      return '\\';
    case 2:
      return '\n';
    case 3:
      return '\r';
    case 4:
      return '\t';
    case 5:
      return String.fromCharCode(8);
    case 6:
      return String.fromCharCode(12);
    case 7:
      return String.fromCharCode(b % 0x20);
    case 8:
      return '漢';
    case 9:
      return '🦀';
    case 10:
      return String.fromCharCode(0x7F);
    default:
      return 'a';
  }
}

iir.SourceLoc _loc(Uint8List input, int k) {
  final b = _at(input, k);
  if (b % 4 == 0) {
    return iir.SourceLoc.synthetic;
  }
  return iir.SourceLoc(1 + b % 12, 1 + _at(input, k + 1) % 20);
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 8) {
      return const OutcomePass();
    }
    final module = iir.IIRModule(name: 'fuzz', language: 'test');
    final nFuncs = _at(input, 0) % 3;
    for (var f = 0; f < nFuncs; f++) {
      final nInstrs = _at(input, 1 + f) % 6;
      module.functions.add(iir.IIRFunction(
        name: 'f$f',
        params: [],
        returnType: 'any',
        instructions: [
          for (var i = 0; i < nInstrs; i++)
            iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any'),
        ],
        sourceMap: [
          for (var i = 0; i < nInstrs; i++) _loc(input, 8 + f * 16 + i * 2),
        ],
      ));
    }
    final trace = ExecutionTrace();
    for (var f = 0; f < nFuncs; f++) {
      final n = module.functions[f].instructions.length;
      if (n == 0) {
        continue;
      }
      trace['f$f'] = {
        for (var i = 0, m = _at(input, 40 + f) % (n + 1); i < m; i++)
          _at(input, 44 + f * 4 + i) % n,
      };
    }
    var path = '';
    for (var i = 0, n = _at(input, 60) % 12; i < n; i++) {
      path += _pathScalar(_at(input, 61 + i));
    }
    cov.recordEdge(input[0] % 32);

    final report = buildReport(module, trace, path);
    final a = toJson(report);
    final b = toJson(report);
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['determinism']);
    }
    cov.recordEdge(40 + a.length % 32);

    // No literal control bytes may leak into the output.
    for (final c in a.runes) {
      if (c < 0x20) {
        return const OutcomeCrash('model-divergence', ['control-leak']);
      }
    }

    // Compactness.
    if (a.contains(': ') || a.contains(', ')) {
      return const OutcomeCrash('model-divergence', ['compact']);
    }

    // Real parse + schema + round-trip.
    final doc = jsonDecode(a) as Map<String, dynamic>;
    if (doc['schema_version'] != 1) {
      return const OutcomeCrash('model-divergence', ['version']);
    }
    final files = doc['files'] as List<dynamic>;
    if (report.coveredLines.isEmpty) {
      if (files.isNotEmpty) {
        return const OutcomeCrash('model-divergence', ['empty']);
      }
      return const OutcomePass();
    }
    if (files.length != 1 ||
        (files[0] as Map<String, dynamic>)['path'] != path) {
      return const OutcomeCrash('model-divergence', ['round-trip']);
    }
    final fm = files[0] as Map<String, dynamic>;
    final lines = fm['lines'] as List<dynamic>;
    if (fm['lines_found'] != lines.length ||
        fm['lines_found'] != report.coveredLines.length) {
      return const OutcomeCrash('model-divergence', ['counts']);
    }
    var hit = 0;
    for (var i = 0; i < lines.length; i++) {
      final lm = lines[i] as Map<String, dynamic>;
      if (lm['line'] != report.coveredLines[i].line ||
          lm['iir_hit_count'] != report.coveredLines[i].iirHitCount) {
        return const OutcomeCrash('model-divergence', ['agreement']);
      }
      if ((lm['iir_hit_count'] as int) > 0) {
        hit++;
      }
    }
    if (fm['lines_hit'] != hit) {
      return const OutcomeCrash('model-divergence', ['hits']);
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
/// 641); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(641)),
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
