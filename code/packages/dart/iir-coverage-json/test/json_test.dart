/// Mirrors of the reference `iir-coverage-json` tests.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_coverage/iir_coverage.dart';
import 'package:coding_adventures_iir_coverage_json/iir_coverage_json.dart';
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
  group('json', () {
    test('empty report yields well formed envelope', () {
      final report = LineCoverageReport.empty();
      final json = toJson(report);
      expect(json, equals('{"schema_version":1,"files":[]}'));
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
      final json = toJson(report);
      const expected = '{"schema_version":1,"files":[{"path":"demo.twig",'
          '"lines_found":2,"lines_hit":2,"lines":['
          '{"line":1,"iir_hit_count":1},{"line":3,"iir_hit_count":1}]}]}';
      expect(json, equals(expected));
    });

    test('multi iir per line records iir hit count', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [
          iir.SourceLoc(5, 1),
          iir.SourceLoc(5, 7),
          iir.SourceLoc(5, 12),
        ]),
      ]);
      final trace = _traceWith('f', [0, 1, 2]);
      final report = buildReport(module, trace, 'src.twig');
      final json = toJson(report);
      expect(json, contains('"iir_hit_count":3'), reason: 'got:\n$json');
      expect(json, contains('"lines_found":1'));
      expect(json, contains('"lines_hit":1'));
    });

    test('lines sorted ascending in json output', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [
          iir.SourceLoc(7, 1),
          iir.SourceLoc(2, 1),
          iir.SourceLoc(5, 1),
        ]),
      ]);
      final trace = _traceWith('f', [0, 1, 2]);
      final report = buildReport(module, trace, 'src.twig');
      final json = toJson(report);
      final p2 = json.indexOf('"line":2');
      final p5 = json.indexOf('"line":5');
      final p7 = json.indexOf('"line":7');
      expect(p2 != -1 && p5 != -1 && p7 != -1, isTrue);
      expect(p2 < p5 && p5 < p7, isTrue);
    });

    test('json escapes quote and backslash in path', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [iir.SourceLoc(1, 1)]),
      ]);
      final trace = _traceWith('f', [0]);
      // Path containing both " and \ — must be escaped, not break JSON.
      final report = buildReport(module, trace, 'a"b\\c.twig');
      final json = toJson(report);
      expect(json, contains('"path":"a\\"b\\\\c.twig"'), reason: 'got:\n$json');
    });

    test('json escapes newlines and control chars in path', () {
      final module = _moduleWith([
        _funcWithSourceMap('f', [iir.SourceLoc(1, 1)]),
      ]);
      final trace = _traceWith('f', [0]);
      final path = 'evil\n\t\r\x07.twig'; // newline/tab/CR/bell
      final report = buildReport(module, trace, path);
      final json = toJson(report);
      // No literal control chars.
      expect(json.contains('\n'), isFalse);
      expect(json.contains('\t'), isFalse);
      expect(json.contains('\r'), isFalse);
      expect(json.contains('\x07'), isFalse);
      // \n/\t/\r appear as escape sequences; bell encoded as bell.
      expect(json, contains(r'\n'));
      expect(json, contains(r'\t'));
      expect(json, contains(r'\r'));
      expect(json, contains('\\u0007'), reason: 'got:\n$json');
    });

    test('unicode passes through verbatim', () {
      // RFC 8259 allows raw UTF-8 in strings (only `"`, `\`, and
      // control chars must be escaped).
      final module = _moduleWith([
        _funcWithSourceMap('f', [iir.SourceLoc(1, 1)]),
      ]);
      final trace = _traceWith('f', [0]);
      final report = buildReport(module, trace, '漢字 🦀.twig');
      final json = toJson(report);
      expect(json, contains('"path":"漢字 🦀.twig"'));
    });

    test('schema version is emitted', () {
      final report = LineCoverageReport.empty();
      final json = toJson(report);
      expect(json.startsWith('{"schema_version":1,'), isTrue);
    });

    test('output is compact no whitespace', () {
      // We don't pretty-print. Tight check that we don't
      // accidentally emit spaces.
      final module = _moduleWith([
        _funcWithSourceMap('f', [iir.SourceLoc(1, 1)]),
      ]);
      final trace = _traceWith('f', [0]);
      final report = buildReport(module, trace, 'x');
      final json = toJson(report);
      expect(json.contains(': '), isFalse);
      expect(json.contains(', '), isFalse);
    });

    test('realistic two file report', () {
      // The v1 build_report tags everything with one file, so this
      // is a single-file realistic case (mirrors the reference,
      // which notes multi-file lands with multi-file support).
      final module = _moduleWith([
        _funcWithSourceMap('main', [
          iir.SourceLoc(1, 1),
          iir.SourceLoc(2, 1),
        ]),
        _funcWithSourceMap('helper', [
          iir.SourceLoc(10, 1),
          iir.SourceLoc(11, 1),
        ]),
      ]);
      final trace = ExecutionTrace()
        ..['main'] = {0, 1}
        ..['helper'] = {0};
      final report = buildReport(module, trace, 'demo.twig');
      final json = toJson(report);
      expect(json, contains('"path":"demo.twig"'));
      expect(json, contains('"lines_found":3'));
      expect(json, contains('"lines_hit":3'));
    });
  });
}
