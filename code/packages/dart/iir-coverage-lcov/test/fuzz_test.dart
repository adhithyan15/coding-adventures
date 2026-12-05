/// Fuzz campaign for `coding_adventures_iir_coverage_lcov`,
/// using the in-lane `fuzz` package: hostile bytes decode into
/// modules, traces, and paths driving [toLcov], and the model
/// asserts determinism, record shape, injection-proofing, and
/// count/DA agreement. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_coverage/iir_coverage.dart';
import 'package:coding_adventures_iir_coverage_lcov/iir_coverage_lcov.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

String _pathScalar(int b) {
  switch (b % 10) {
    case 0:
      return '\n';
    case 1:
      return '\r';
    case 2:
      return 'end_of_record';
    case 3:
      return 'SF:fake';
    case 4:
      return '\nSF:fake\nend_of_record\n';
    case 5:
      return '漢';
    case 6:
      return ' ';
    case 7:
      return '\t';
    case 8:
      return 'DA:1,9';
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
    for (var i = 0, n = _at(input, 60) % 10; i < n; i++) {
      path += _pathScalar(_at(input, 61 + i));
    }
    cov.recordEdge(input[0] % 32);

    final report = buildReport(module, trace, path);
    final a = toLcov(report);
    final b = toLcov(report);
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['determinism']);
    }
    cov.recordEdge(40 + a.length % 32);

    if (report.coveredLines.isEmpty) {
      if (a.isNotEmpty) {
        return const OutcomeCrash('model-divergence', ['empty']);
      }
      return const OutcomePass();
    }
    // Shape: one record, trailing newline, ascending DA lines.
    if (!a.endsWith('\n') || !a.startsWith('TN:\nSF:')) {
      return const OutcomeCrash('model-divergence', ['shape']);
    }
    if ('\nend_of_record\n'.allMatches(a).length != 1 ||
        '\nSF:'.allMatches(a).length > 1) {
      return const OutcomeCrash('model-divergence', ['injection']);
    }
    if (a.contains('\r')) {
      return const OutcomeCrash('model-divergence', ['cr-leak']);
    }
    var prevLine = -1;
    var nDa = 0;
    for (final line in a.split('\n')) {
      if (line.startsWith('DA:')) {
        nDa++;
        final num = int.parse(line.substring(3).split(',')[0]);
        if (num <= prevLine) {
          return const OutcomeCrash('model-divergence', ['sorted']);
        }
        prevLine = num;
      }
    }
    if (nDa != report.coveredLines.length) {
      return const OutcomeCrash('model-divergence', ['da-count']);
    }
    final lf = RegExp(r'LF:(\d+)').firstMatch(a)!.group(1);
    final lh = RegExp(r'LH:(\d+)').firstMatch(a)!.group(1);
    if (lf != '${report.totalLinesCovered()}' ||
        lh != '${report.totalLinesCovered()}') {
      return const OutcomeCrash('model-divergence', ['counts']);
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
/// 642); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(642)),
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
