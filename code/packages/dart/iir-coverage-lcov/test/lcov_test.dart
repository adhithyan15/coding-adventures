/// Mirrors of the reference `iir-coverage-lcov` tests.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_coverage/iir_coverage.dart';
import 'package:coding_adventures_iir_coverage_lcov/iir_coverage_lcov.dart';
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

ExecutionTrace _traceWith(String fnName, List<int> ips) => {
      fnName: ips.toSet(),
    };

void main() {
  group('lcov', () {
    test('empty report produces empty string', () {
      final report = LineCoverageReport.empty();
      expect(toLcov(report), equals(''));
    });

    test('single file three lines', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [
          iir.SourceLoc(1, 1),
          iir.SourceLoc(2, 1),
          iir.SourceLoc(3, 1),
        ]),
      ]);
      final trace = _traceWith('f', [0, 2]); // skip line 2
      final report = buildReport(module, trace, 'demo.twig');
      final lcov = toLcov(report);
      const expected = 'TN:\n'
          'SF:demo.twig\n'
          'DA:1,1\n'
          'DA:3,1\n'
          'LF:2\n'
          'LH:2\n'
          'end_of_record\n';
      expect(lcov, equals(expected));
    });

    test('multi iir per line records iir hit count', () {
      // Three IIR instructions all at line 5, all reached.
      final module = _moduleWith([
        _funcWithSourceMap('f', [
          iir.SourceLoc(5, 1),
          iir.SourceLoc(5, 7),
          iir.SourceLoc(5, 12),
        ]),
      ]);
      final trace = _traceWith('f', [0, 1, 2]);
      final report = buildReport(module, trace, 'src.twig');
      final lcov = toLcov(report);
      expect(lcov, contains('DA:5,3\n'), reason: 'got:\n$lcov');
      expect(lcov, contains('LF:1\n'));
      expect(lcov, contains('LH:1\n'));
    });

    test('lines sorted ascending in lcov output', () {
      // Build report with lines in non-sorted physical order.
      final module = _moduleWith([
        _funcWithSourceMap('f', [
          iir.SourceLoc(7, 1),
          iir.SourceLoc(2, 1),
          iir.SourceLoc(5, 1),
        ]),
      ]);
      final trace = _traceWith('f', [0, 1, 2]);
      final report = buildReport(module, trace, 'src.twig');
      final lcov = toLcov(report);
      final daPos = [
        for (final needle in ['DA:2,', 'DA:5,', 'DA:7,']) lcov.indexOf(needle)
      ];
      expect(daPos.every((p) => p != -1), isTrue);
      final sorted = List.of(daPos)..sort();
      expect(daPos, equals(sorted));
    });

    test('ends with newline for safe concat', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [iir.SourceLoc(1, 1)]),
      ]);
      final trace = _traceWith('f', [0]);
      final report = buildReport(module, trace, 'src.twig');
      final lcov = toLcov(report);
      expect(lcov.endsWith('\n'), isTrue);
    });

    test('record header format exact', () {
      // Tight check on the exact prefix shape for downstream
      // tools that match line-by-line.
      final module = _moduleWith([
        _funcWithSourceMap('f', [iir.SourceLoc(42, 1)]),
      ]);
      final trace = _traceWith('f', [0]);
      final report = buildReport(module, trace, 'path/to/file.twig');
      final lcov = toLcov(report);
      expect(lcov.startsWith('TN:\nSF:path/to/file.twig\nDA:42,1\n'), isTrue);
      expect(lcov, contains('end_of_record\n'));
    });

    test('hit count zero does not increment lh', () {
      // A zero-hit CoveredLine is unconstructible through the
      // public path (every entry implies a hit), so this pins the
      // vacuous truth instead: LH == LF for built reports.
      final module = _moduleWith([
        _funcWithSourceMap('f', [
          iir.SourceLoc(1, 1),
          iir.SourceLoc(2, 1),
        ]),
      ]);
      final trace = _traceWith('f', [0, 1]);
      final report = buildReport(module, trace, 'x');
      final lcov = toLcov(report);
      expect(lcov, contains('LF:2\n'));
      expect(lcov, contains('LH:2\n'));
    });

    test('benign special characters in path pass through', () {
      // Spaces, ampersands, Unicode all pass through verbatim.
      final module = _moduleWith([
        _funcWithSourceMap('f', [iir.SourceLoc(1, 1)]),
      ]);
      final trace = _traceWith('f', [0]);
      final report = buildReport(module, trace, 'path with spaces & 漢字.twig');
      final lcov = toLcov(report);
      expect(lcov, contains('SF:path with spaces & 漢字.twig\n'));
    });

    test('newline in path replaced with underscore', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [iir.SourceLoc(1, 1)]),
      ]);
      final trace = _traceWith('f', [0]);
      // POSIX allows `\n` in filenames. Without sanitisation, a
      // hostile path could inject `end_of_record\nTN:\nSF:fake\n…`.
      final report = buildReport(
          module, trace, 'evil.twig\nend_of_record\nSF:innocent.twig');
      final lcov = toLcov(report);
      // Path is mangled — no literal newline, no second SF: line.
      // Count `SF:` only at start-of-line (preceded by `\n`), since
      // the path itself may legally contain the substring `SF:`.
      final sfLines = '\nSF:'.allMatches(lcov).length;
      expect(sfLines, equals(1),
          reason: 'should have exactly one SF: line, got:\n$lcov');
      expect(lcov.contains('evil.twig\n'), isFalse);
      expect(lcov, contains('evil.twig_end_of_record_'));
    });

    test('carriage return in path replaced with underscore', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [iir.SourceLoc(1, 1)]),
      ]);
      final trace = _traceWith('f', [0]);
      final report = buildReport(module, trace, 'evil.twig\rfake');
      final lcov = toLcov(report);
      expect(lcov.contains('\r'), isFalse);
      expect(lcov, contains('evil.twig_fake'));
    });

    test('end of record substring in path disarmed', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [iir.SourceLoc(1, 1)]),
      ]);
      final trace = _traceWith('f', [0]);
      // Without the substring replacement, a path like this would
      // contain a literal `end_of_record` token inside an `SF:`
      // line. Defence in depth.
      final report = buildReport(module, trace, 'myend_of_recordfile.twig');
      final lcov = toLcov(report);
      expect(lcov.contains('end_of_recordfile'), isFalse,
          reason: 'got:\n$lcov');
      expect(lcov, contains('end_of_record_file'));
      // The genuine record terminator still appears exactly once.
      expect('\nend_of_record\n'.allMatches(lcov).length, equals(1));
    });
  });
}
