/// Mirrors of the reference `iir-coverage` tests.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_coverage/iir_coverage.dart';
import 'package:test/test.dart';

iir.IIRInstr _instr() => iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any');

iir.IIRFunction _funcWithSourceMap(String name, List<iir.SourceLoc> locs) =>
    iir.IIRFunction(
      name: name,
      params: [],
      returnType: 'any',
      instructions: [for (final _ in locs) _instr()],
      sourceMap: locs,
    );

iir.IIRModule _moduleWith(List<iir.IIRFunction> functions) =>
    iir.IIRModule(name: 'test', language: 'test')..functions.addAll(functions);

iir.IIRModule _emptyModule() => iir.IIRModule(name: 'test', language: 'test');

ExecutionTrace _trace() => {};

void _add(ExecutionTrace t, String fnName, List<int> ips) =>
    (t[fnName] ??= {}).addAll(ips);

void main() {
  group('empty cases', () {
    test('empty trace yields empty report', () {
      final module = _emptyModule();
      final report = buildReport(module, _trace(), 'x.twig');
      expect(report.totalLinesCovered(), equals(0));
      expect(report.linesForFile('x.twig'), isEmpty);
    });

    test('empty module with empty trace is ok', () {
      final module = _emptyModule();
      final report = buildReport(module, _trace(), 'x.twig');
      expect(report.coveredLines, isEmpty);
      expect(report.totalIirHits(), equals(0));
    });
  });

  group('basic projection', () {
    test('single function single line', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [
          iir.SourceLoc(3, 1),
          iir.SourceLoc(3, 5),
          iir.SourceLoc(3, 9),
        ]),
      ]);
      final t = _trace();
      _add(t, 'f', [0, 1, 2]);
      final report = buildReport(module, t, 'src.twig');
      expect(
          report.coveredLines,
          equals(
              [const CoveredLine(file: 'src.twig', line: 3, iirHitCount: 3)]));
    });

    test('lines sorted ascending', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [
          iir.SourceLoc(7, 1),
          iir.SourceLoc(2, 1),
          iir.SourceLoc(5, 1),
        ]),
      ]);
      final t = _trace();
      _add(t, 'f', [0, 1, 2]);
      final report = buildReport(module, t, 'src.twig');
      final lines = [for (final cl in report.coveredLines) cl.line];
      expect(lines, equals([2, 5, 7]));
    });

    test('unhit instructions do not appear', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [
          iir.SourceLoc(1, 1),
          iir.SourceLoc(2, 1),
          iir.SourceLoc(3, 1),
        ]),
      ]);
      final t = _trace();
      _add(t, 'f', [0, 2]); // Skip IP 1 → line 2 not covered.
      final report = buildReport(module, t, 'src.twig');
      final lines = [for (final cl in report.coveredLines) cl.line];
      expect(lines, equals([1, 3]));
    });
  });

  group('synthetic positions', () {
    test('synthetic positions excluded', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [
          iir.SourceLoc(1, 1),
          iir.SourceLoc.synthetic,
          iir.SourceLoc(2, 1),
          iir.SourceLoc.synthetic,
        ]),
      ]);
      final t = _trace();
      _add(t, 'f', [0, 1, 2, 3]);
      final report = buildReport(module, t, 'src.twig');
      final lines = [for (final cl in report.coveredLines) cl.line];
      expect(lines, equals([1, 2]));
      // IIR hit count reflects only the non-synthetic ones (1 each).
      expect(report.totalIirHits(), equals(2));
    });

    test('report with only synthetic hits is empty', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [
          iir.SourceLoc.synthetic,
          iir.SourceLoc.synthetic,
        ]),
      ]);
      final t = _trace();
      _add(t, 'f', [0, 1]);
      final report = buildReport(module, t, 'src.twig');
      expect(report.totalLinesCovered(), equals(0));
    });
  });

  group('aggregation', () {
    test('hit count aggregates distinct ips at same line', () {
      // Three IIR instructions at line 5; all three ran.
      final module = _moduleWith([
        _funcWithSourceMap('f', [
          iir.SourceLoc(5, 1),
          iir.SourceLoc(5, 7),
          iir.SourceLoc(5, 12),
          iir.SourceLoc(6, 1),
        ]),
      ]);
      final t = _trace();
      _add(t, 'f', [0, 1, 2, 3]);
      final report = buildReport(module, t, 'src.twig');
      final line5 = report.coveredLines.firstWhere((cl) => cl.line == 5);
      expect(line5.iirHitCount, equals(3));
      final line6 = report.coveredLines.firstWhere((cl) => cl.line == 6);
      expect(line6.iirHitCount, equals(1));
    });

    test('multiple functions share lines correctly', () {
      // Two functions both with an IIR instruction at line 10 — the
      // (function, ip) tuple keys the dedup so both contribute.
      final module = _moduleWith([
        _funcWithSourceMap('f', [iir.SourceLoc(10, 1)]),
        _funcWithSourceMap('g', [iir.SourceLoc(10, 5)]),
      ]);
      final t = _trace();
      _add(t, 'f', [0]);
      _add(t, 'g', [0]);
      final report = buildReport(module, t, 'src.twig');
      final line10 = report.coveredLines[0];
      expect(line10.line, equals(10));
      expect(line10.iirHitCount, equals(2));
    });
  });

  group('helper queries', () {
    test('lines for file returns sorted lines', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [
          iir.SourceLoc(3, 1),
          iir.SourceLoc(7, 1),
          iir.SourceLoc(1, 1),
        ]),
      ]);
      final t = _trace();
      _add(t, 'f', [0, 1, 2]);
      final report = buildReport(module, t, 'src.twig');
      expect(report.linesForFile('src.twig'), equals([1, 3, 7]));
      expect(report.linesForFile('other.twig'), isEmpty);
    });

    test('files returns distinct paths', () {
      // Single-file v1: every line tagged with the same file.
      final module = _moduleWith([
        _funcWithSourceMap('f', [iir.SourceLoc(1, 1)]),
      ]);
      final t = _trace();
      _add(t, 'f', [0]);
      final report = buildReport(module, t, 'src.twig');
      expect(report.files(), equals(['src.twig']));
    });
  });

  group('error cases', () {
    test('unknown function in trace errors', () {
      final module = _emptyModule();
      final t = _trace();
      _add(t, 'missing', [0]);
      expect(
          () => buildReport(module, t, 'src.twig'),
          throwsA(isA<UnknownFunction>()
              .having((e) => e.name, 'name', equals('missing'))));
    });

    test('ip out of bounds errors', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [
          iir.SourceLoc(1, 1),
          iir.SourceLoc(2, 1),
        ]),
      ]);
      final t = _trace();
      _add(t, 'f', [5]); // function only has 2 instructions
      try {
        buildReport(module, t, 'src.twig');
        fail('expected IpOutOfBounds');
      } on IpOutOfBounds catch (e) {
        expect(e.ip, equals(5));
        expect(e.instructionCount, equals(2));
      }
    });

    test('source map drift errors', () {
      // Hand-build a function with mismatched source_map vs
      // instructions.
      final func = iir.IIRFunction(
        name: 'f',
        params: [],
        returnType: 'any',
        instructions: [_instr(), _instr()],
        sourceMap: [iir.SourceLoc(1, 1)], // length mismatch
      );
      final module = _moduleWith([func]);
      final t = _trace();
      _add(t, 'f', [0]);
      try {
        buildReport(module, t, 'src.twig');
        fail('expected SourceMapDriftedFromInstructions');
      } on SourceMapDriftedFromInstructions catch (e) {
        expect(e.instructionsLen, equals(2));
        expect(e.sourceMapLen, equals(1));
      }
    });

    test('coverage error displays', () {
      const e = UnknownFunction('ghost');
      expect(e.toString(), equals('trace references unknown function `ghost`'));
      const e2 = IpOutOfBounds(function: 'f', ip: 9, instructionCount: 3);
      expect(
          e2.toString(),
          equals(
              'trace references IP 9 in `f` but it has only 3 instructions'));
    });
  });

  group('realistic trace', () {
    test('realistic two function trace', () {
      // main: 3 lines (1, 2, 3) — all hit.
      // helper: 2 lines (10, 11) — only first hit.
      final module = _moduleWith([
        _funcWithSourceMap('main', [
          iir.SourceLoc(1, 1),
          iir.SourceLoc(2, 1),
          iir.SourceLoc(2, 5),
          iir.SourceLoc(3, 1),
        ]),
        _funcWithSourceMap('helper', [
          iir.SourceLoc(10, 1),
          iir.SourceLoc(11, 1),
        ]),
      ]);
      final t = _trace();
      _add(t, 'main', [0, 1, 2, 3]);
      _add(t, 'helper', [0]);
      final report = buildReport(module, t, 'demo.twig');
      expect(report.linesForFile('demo.twig'), equals([1, 2, 3, 10]));
      expect(report.totalLinesCovered(), equals(4));
      // Line 2 has 2 IIR hits, the rest 1.
      final line2 = report.coveredLines.firstWhere((cl) => cl.line == 2);
      expect(line2.iirHitCount, equals(2));
    });
  });
}
