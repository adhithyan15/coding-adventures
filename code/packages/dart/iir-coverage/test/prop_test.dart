/// Property tests for `coding_adventures_iir_coverage`, using the
/// in-lane `pbt` package: determinism, report shape laws, a
/// model-based projection check, empty-input laws, and error
/// precedence — all with fixed seeds.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_coverage/iir_coverage.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<BigInt> _smallInt() => Gen.integer(BigInt.zero, BigInt.from(9));

/// Source locations: small lines/columns, sometimes synthetic, and
/// sometimes line-0-with-column (not synthetic — kept).
Gen<iir.SourceLoc> _loc() => Gen.oneOf([
      Gen.tuple2(_smallInt(), _smallInt())
          .map((t) => iir.SourceLoc(t.$1.toInt() + 1, t.$2.toInt() + 1)),
      Gen.constant(iir.SourceLoc.synthetic),
      _smallInt().map((c) => iir.SourceLoc(0, c.toInt() + 1)),
    ]);

/// A module with 0–3 functions plus a valid trace (every entry names
/// a real function with in-bounds ips).
Gen<(iir.IIRModule, ExecutionTrace)> _moduleAndTrace() =>
    Gen.list(0, 3, Gen.list(0, 5, _loc())).map((allLocs) {
      final module = iir.IIRModule(name: 'prop', language: 'test');
      final trace = ExecutionTrace();
      for (var i = 0; i < allLocs.length; i++) {
        final name = 'f$i';
        module.functions.add(iir.IIRFunction(
          name: name,
          params: [],
          returnType: 'any',
          instructions: [
            for (final _ in allLocs[i])
              iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any'),
          ],
          sourceMap: allLocs[i],
        ));
        // Hit a prefix of the ips (possibly all, possibly none).
        final n = allLocs[i].length;
        final take = n == 0 ? 0 : (i * 2 + 1) % (n + 1);
        if (take > 0) {
          trace[name] = {for (var ip = 0; ip < take; ip++) ip};
        }
      }
      return (module, trace);
    });

String _render(LineCoverageReport r) =>
    r.coveredLines.map((c) => '${c.file}|${c.line}|${c.iirHitCount}').join(';');

void main() {
  group('properties', () {
    test('buildReport is deterministic', () {
      final gen = _moduleAndTrace();
      _check(
        'report determinism',
        checkProperty<(iir.IIRModule, ExecutionTrace)>(
          BigInt.from(3901),
          PbtOptions(numTests: 200, seed: BigInt.from(3901)),
          (rng) => gen.sample(rng),
          (t) {
            LineCoverageReport a;
            LineCoverageReport b;
            try {
              a = buildReport(t.$1, t.$2, 'prop.twig');
              b = buildReport(t.$1, t.$2, 'prop.twig');
            } catch (_) {
              return false; // valid inputs never throw
            }
            return a == b && _render(a) == _render(b);
          },
        ),
      );
    });

    test('report shape laws hold', () {
      final gen = _moduleAndTrace();
      _check(
        'report shape',
        checkProperty<(iir.IIRModule, ExecutionTrace)>(
          BigInt.from(3902),
          PbtOptions(numTests: 200, seed: BigInt.from(3902)),
          (rng) => gen.sample(rng),
          (t) {
            final r = buildReport(t.$1, t.$2, 'prop.twig');
            final cls = r.coveredLines;
            // Sorted ascending by (file, line).
            for (var i = 1; i < cls.length; i++) {
              final p = cls[i - 1], c = cls[i];
              if (p.file.compareTo(c.file) > 0) return false;
              if (p.file == c.file && p.line >= c.line) return false;
            }
            if (r.totalLinesCovered() != cls.length) return false;
            var sum = 0;
            for (final c in cls) {
              sum += c.iirHitCount;
            }
            if (r.totalIirHits() != sum) return false;
            // linesForFile agrees with the filter; files agree too.
            final forFile = r.linesForFile('prop.twig');
            if (forFile.length != cls.length) return false;
            for (var i = 0; i < cls.length; i++) {
              if (forFile[i] != cls[i].line) return false;
            }
            if (!r.linesForFile('missing.twig').isEmpty) return false;
            final files = r.files();
            if (cls.isEmpty) {
              if (files.isNotEmpty) return false;
            } else if (files.length != 1 || files[0] != 'prop.twig') {
              return false;
            }
            return true;
          },
        ),
      );
    });

    test('projection matches a direct model', () {
      // Recompute the expected report from first principles: hit
      // every traced ip, drop synthetics, group by line.
      final gen = _moduleAndTrace();
      _check(
        'model agreement',
        checkProperty<(iir.IIRModule, ExecutionTrace)>(
          BigInt.from(3903),
          PbtOptions(numTests: 200, seed: BigInt.from(3903)),
          (rng) => gen.sample(rng),
          (t) {
            final module = t.$1, trace = t.$2;
            final byName = {for (final f in module.functions) f.name: f};
            final expected = <int, Set<(String, int)>>{};
            for (final e in trace.entries) {
              final func = byName[e.key]!;
              for (final ip in e.value) {
                final loc = func.sourceMap[ip];
                if (loc.isSynthetic()) {
                  continue;
                }
                (expected[loc.line] ??= {}).add((e.key, ip));
              }
            }
            final r = buildReport(module, trace, 'm.twig');
            if (r.totalLinesCovered() != expected.length) return false;
            for (final c in r.coveredLines) {
              if (c.file != 'm.twig') return false;
              final want = expected[c.line];
              if (want == null || want.length != c.iirHitCount) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('empty inputs stay empty', () {
      final gen = Gen.list(0, 2, Gen.list(0, 4, _loc()));
      _check(
        'empty laws',
        checkProperty<List<List<iir.SourceLoc>>>(
          BigInt.from(3904),
          PbtOptions(numTests: 200, seed: BigInt.from(3904)),
          (rng) => gen.sample(rng),
          (allLocs) {
            final module = iir.IIRModule(name: 'e', language: 'test');
            for (var i = 0; i < allLocs.length; i++) {
              module.functions.add(iir.IIRFunction(
                name: 'f$i',
                params: [],
                returnType: 'any',
                instructions: [
                  for (final _ in allLocs[i])
                    iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any'),
                ],
                sourceMap: allLocs[i],
              ));
            }
            // Empty trace over any module is an empty report.
            final r = buildReport(module, {}, 'e.twig');
            if (!r.coveredLines.isEmpty ||
                r.totalLinesCovered() != 0 ||
                r.totalIirHits() != 0) {
              return false;
            }
            // All-synthetic hits also yield an empty report.
            final synth = iir.IIRModule(name: 's', language: 'test')
              ..functions.add(iir.IIRFunction(
                name: 'f',
                params: [],
                returnType: 'any',
                instructions: [
                  iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any'),
                  iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any'),
                ],
                sourceMap: [
                  iir.SourceLoc.synthetic,
                  iir.SourceLoc.synthetic,
                ],
              ));
            return buildReport(
                    synth,
                    {
                      'f': {0, 1}
                    },
                    's.twig')
                .coveredLines
                .isEmpty;
          },
        ),
      );
    });

    test('single bad entry reports exactly itself', () {
      // One unknown function / one bad ip / one drifted map each
      // produce exactly their own error with exact fields.
      final gen = Gen.integer(BigInt.zero, BigInt.from(2));
      _check(
        'error precision',
        checkProperty<BigInt>(
          BigInt.from(3905),
          PbtOptions(numTests: 60, seed: BigInt.from(3905)),
          (rng) => gen.sample(rng),
          (which) {
            final module = iir.IIRModule(name: 'e', language: 'test')
              ..functions.add(iir.IIRFunction(
                name: 'f',
                params: [],
                returnType: 'any',
                instructions: [
                  iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any'),
                  iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any'),
                ],
                sourceMap: [iir.SourceLoc(1, 1), iir.SourceLoc(2, 1)],
              ));
            switch (which.toInt()) {
              case 0:
                try {
                  buildReport(
                      module,
                      {
                        'ghost': {0}
                      },
                      'e.twig');
                  return false;
                } on UnknownFunction catch (e) {
                  return e.name == 'ghost';
                }
              case 1:
                try {
                  buildReport(
                      module,
                      {
                        'f': {7}
                      },
                      'e.twig');
                  return false;
                } on IpOutOfBounds catch (e) {
                  return e.function == 'f' &&
                      e.ip == 7 &&
                      e.instructionCount == 2;
                }
              default:
                final drifted = iir.IIRModule(name: 'e', language: 'test')
                  ..functions.add(iir.IIRFunction(
                    name: 'f',
                    params: [],
                    returnType: 'any',
                    instructions: [
                      iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any'),
                    ],
                    sourceMap: [
                      iir.SourceLoc(1, 1),
                      iir.SourceLoc(2, 1),
                    ],
                  ));
                try {
                  buildReport(
                      drifted,
                      {
                        'f': {0}
                      },
                      'e.twig');
                  return false;
                } on SourceMapDriftedFromInstructions catch (e) {
                  return e.instructionsLen == 1 && e.sourceMapLen == 2;
                }
            }
          },
        ),
      );
    });
  });
}
