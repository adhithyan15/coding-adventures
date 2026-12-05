/// Edge tests: branches and corners the reference mirrors do not reach.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_coverage/iir_coverage.dart';
import 'package:test/test.dart';

iir.IIRInstr _instr() => iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any');

iir.IIRFunction _func(String name, List<iir.SourceLoc> locs) => iir.IIRFunction(
      name: name,
      params: [],
      returnType: 'any',
      instructions: [for (final _ in locs) _instr()],
      sourceMap: locs,
    );

iir.IIRModule _module(List<iir.IIRFunction> funcs) =>
    iir.IIRModule(name: 'test', language: 'test')..functions.addAll(funcs);

void main() {
  group('projection edges', () {
    test('negative ip fails closed with IpOutOfBounds', () {
      final module = _module([
        _func('f', [iir.SourceLoc(1, 1)])
      ]);
      try {
        buildReport(
            module,
            {
              'f': {-1}
            },
            'src.twig');
        fail('expected IpOutOfBounds');
      } on IpOutOfBounds catch (e) {
        expect(e.ip, equals(-1));
        expect(e.function, equals('f'));
        expect(e.instructionCount, equals(1));
      }
    });

    test('empty ip set contributes nothing', () {
      final module = _module([
        _func('f', [iir.SourceLoc(1, 1)])
      ]);
      final report = buildReport(module, {'f': <int>{}}, 'src.twig');
      expect(report.totalLinesCovered(), equals(0));
    });

    test('multi-error precedence follows trace order', () {
      // Two unknown functions: the first-inserted entry is reported.
      // (The reference iterates a HashMap, so its choice is
      // nondeterministic; this port refines it to insertion order.)
      final module = iir.IIRModule(name: 'test', language: 'test');
      try {
        buildReport(
            module,
            {
              'aaa': {0},
              'zzz': {0},
            },
            'src.twig');
        fail('expected UnknownFunction');
      } on UnknownFunction catch (e) {
        expect(e.name, equals('aaa'));
      }
      try {
        buildReport(
            module,
            {
              'zzz': {0},
              'aaa': {0},
            },
            'src.twig');
        fail('expected UnknownFunction');
      } on UnknownFunction catch (e) {
        expect(e.name, equals('zzz'));
      }
    });

    test('duplicate function names resolve to the last', () {
      // Matches the reference index build (later inserts overwrite).
      final module = _module([
        _func('f', [iir.SourceLoc(1, 1)]),
        _func('f', [
          iir.SourceLoc(9, 1),
          iir.SourceLoc(9, 2),
          iir.SourceLoc(9, 3),
        ]),
      ]);
      final report = buildReport(
          module,
          {
            'f': {2}
          },
          'src.twig');
      expect(report.linesForFile('src.twig'), equals([9]));
    });

    test('covered lines view is unmodifiable', () {
      final module = _module([
        _func('f', [iir.SourceLoc(1, 1)])
      ]);
      final report = buildReport(
          module,
          {
            'f': {0}
          },
          'src.twig');
      expect(
          () => report.coveredLines
              .add(const CoveredLine(file: 'x', line: 1, iirHitCount: 1)),
          throwsUnsupportedError);
    });

    test('empty report factory', () {
      final r = LineCoverageReport.empty();
      expect(r.totalLinesCovered(), equals(0));
      expect(r.coveredLines, isEmpty);
      expect(r.totalIirHits(), equals(0));
      expect(r.files(), isEmpty);
      expect(r.linesForFile('anything'), isEmpty);
    });
  });

  group('equality edges', () {
    test('covered line equality and hash codes', () {
      const make = CoveredLine.new;
      expect(
          make(file: 'a', line: 1, iirHitCount: 2) ==
              make(file: 'a', line: 1, iirHitCount: 2),
          isTrue);
      expect(
          make(file: 'a', line: 1, iirHitCount: 2) ==
              make(file: 'b', line: 1, iirHitCount: 2),
          isFalse);
      expect(
          make(file: 'a', line: 1, iirHitCount: 2) ==
              make(file: 'a', line: 9, iirHitCount: 2),
          isFalse);
      expect(
          make(file: 'a', line: 1, iirHitCount: 2) ==
              make(file: 'a', line: 1, iirHitCount: 3),
          isFalse);
      expect(make(file: 'a', line: 1, iirHitCount: 2) == 'a:1', isFalse);
      expect(make(file: 'a', line: 1, iirHitCount: 2).hashCode,
          equals(make(file: 'a', line: 1, iirHitCount: 2).hashCode));
    });

    test('report equality and hash codes', () {
      LineCoverageReport build() => buildReport(
          _module([
            _func('f', [iir.SourceLoc(1, 1), iir.SourceLoc(2, 1)])
          ]),
          {
            'f': {0, 1}
          },
          'src.twig');
      final a = build();
      final b = build();
      expect(a == b, isTrue);
      expect(a.hashCode, equals(b.hashCode));
      expect(a == LineCoverageReport.empty(), isFalse);
      expect(LineCoverageReport.empty() == LineCoverageReport.empty(), isTrue);
      final fewer = buildReport(
          _module([
            _func('f', [iir.SourceLoc(1, 1), iir.SourceLoc(2, 1)])
          ]),
          {
            'f': {0}
          },
          'src.twig');
      expect(a == fewer, isFalse);
      final otherFile = buildReport(
          _module([
            _func('f', [iir.SourceLoc(1, 1), iir.SourceLoc(2, 1)])
          ]),
          {
            'f': {0, 1}
          },
          'other.twig');
      expect(a == otherFile, isFalse);
      expect(a == 'report', isFalse);
    });

    test('error equality, hash codes, and displays', () {
      expect(const UnknownFunction('a') == const UnknownFunction('a'), isTrue);
      expect(const UnknownFunction('a') == const UnknownFunction('b'), isFalse);
      expect(const UnknownFunction('a') == 'a', isFalse);
      expect(const UnknownFunction('a').hashCode,
          equals(const UnknownFunction('a').hashCode));

      const ip = IpOutOfBounds(function: 'f', ip: 9, instructionCount: 3);
      expect(
          ip == const IpOutOfBounds(function: 'f', ip: 9, instructionCount: 3),
          isTrue);
      expect(
          ip == const IpOutOfBounds(function: 'g', ip: 9, instructionCount: 3),
          isFalse);
      expect(
          ip == const IpOutOfBounds(function: 'f', ip: 8, instructionCount: 3),
          isFalse);
      expect(
          ip == const IpOutOfBounds(function: 'f', ip: 9, instructionCount: 4),
          isFalse);
      expect(ip == const UnknownFunction('f'), isFalse);
      expect(
          ip.hashCode,
          equals(const IpOutOfBounds(function: 'f', ip: 9, instructionCount: 3)
              .hashCode));

      const drift = SourceMapDriftedFromInstructions(
          function: 'f', instructionsLen: 2, sourceMapLen: 1);
      expect(
          drift ==
              const SourceMapDriftedFromInstructions(
                  function: 'f', instructionsLen: 2, sourceMapLen: 1),
          isTrue);
      expect(
          drift ==
              const SourceMapDriftedFromInstructions(
                  function: 'g', instructionsLen: 2, sourceMapLen: 1),
          isFalse);
      expect(
          drift ==
              const SourceMapDriftedFromInstructions(
                  function: 'f', instructionsLen: 3, sourceMapLen: 1),
          isFalse);
      expect(
          drift ==
              const SourceMapDriftedFromInstructions(
                  function: 'f', instructionsLen: 2, sourceMapLen: 5),
          isFalse);
      expect(drift == 'drift', isFalse);
      expect(
          drift.hashCode,
          equals(const SourceMapDriftedFromInstructions(
                  function: 'f', instructionsLen: 2, sourceMapLen: 1)
              .hashCode));
      expect(
          drift.toString(),
          equals('function `f` has 2 instructions but 1 source-map '
              'entries (lockstep violated)'));
    });
  });
}
