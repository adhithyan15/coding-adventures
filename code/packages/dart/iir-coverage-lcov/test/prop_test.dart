/// Property tests for `coding_adventures_iir_coverage_lcov`,
/// using the in-lane `pbt` package: determinism, record-shape
/// laws, sanitiser injection-proofing, count agreement, and DA
/// agreement — all with fixed seeds.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_coverage/iir_coverage.dart';
import 'package:coding_adventures_iir_coverage_lcov/iir_coverage_lcov.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<BigInt> _smallInt() => Gen.integer(BigInt.zero, BigInt.from(12));

/// Path segments: safe atoms plus injection attempts.
Gen<String> _path() => Gen.list(0, 4, Gen.integer(BigInt.zero, BigInt.from(9)))
    .map((cs) => cs.map((c) {
          switch (c.toInt()) {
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
              return 'a';
            default:
              return '.twig';
          }
        }).join());

Gen<iir.SourceLoc> _loc() => Gen.oneOf([
      Gen.tuple2(_smallInt(), _smallInt())
          .map((t) => iir.SourceLoc(t.$1.toInt() + 1, t.$2.toInt() + 1)),
      Gen.constant(iir.SourceLoc.synthetic),
    ]);

Gen<(iir.IIRModule, ExecutionTrace, String)> _case() =>
    Gen.tuple3(Gen.list(0, 2, Gen.list(0, 5, _loc())), Gen.boolean(), _path())
        .map((t) {
      final module = iir.IIRModule(name: 'prop', language: 'test');
      final trace = ExecutionTrace();
      for (var i = 0; i < t.$1.length; i++) {
        module.functions.add(iir.IIRFunction(
          name: 'f$i',
          params: [],
          returnType: 'any',
          instructions: [
            for (final _ in t.$1[i])
              iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any'),
          ],
          sourceMap: t.$1[i],
        ));
        if (t.$2 && t.$1[i].isNotEmpty) {
          trace['f$i'] = {for (var ip = 0; ip < t.$1[i].length; ip++) ip};
        }
      }
      return (module, trace, t.$3);
    });

void main() {
  group('properties', () {
    test('toLcov is deterministic', () {
      final gen = _case();
      _check(
        'lcov determinism',
        checkProperty<(iir.IIRModule, ExecutionTrace, String)>(
          BigInt.from(4201),
          PbtOptions(numTests: 200, seed: BigInt.from(4201)),
          (rng) => gen.sample(rng),
          (t) {
            final r = buildReport(t.$1, t.$2, t.$3);
            return toLcov(r) == toLcov(r);
          },
        ),
      );
    });

    test('records have the documented shape', () {
      final gen = _case();
      _check(
        'record shape',
        checkProperty<(iir.IIRModule, ExecutionTrace, String)>(
          BigInt.from(4202),
          PbtOptions(numTests: 200, seed: BigInt.from(4202)),
          (rng) => gen.sample(rng),
          (t) {
            final r = buildReport(t.$1, t.$2, t.$3);
            final lcov = toLcov(r);
            if (r.coveredLines.isEmpty) {
              return lcov.isEmpty;
            }
            // Ends with newline; exactly one record (single-file v1).
            if (!lcov.endsWith('\n')) {
              return false;
            }
            if ('\nend_of_record\n'.allMatches(lcov).length != 1) {
              return false;
            }
            if (!lcov.startsWith('TN:\nSF:')) {
              return false;
            }
            // DA lines ascending by line number.
            final daLines = <int>[];
            for (final line in lcov.split('\n')) {
              if (line.startsWith('DA:')) {
                daLines.add(int.parse(line.substring(3).split(',')[0]));
              }
            }
            for (var i = 1; i < daLines.length; i++) {
              if (daLines[i] <= daLines[i - 1]) {
                return false;
              }
            }
            return daLines.length == r.coveredLines.length;
          },
        ),
      );
    });

    test('hostile paths cannot inject records', () {
      final gen = _case();
      _check(
        'injection-proof',
        checkProperty<(iir.IIRModule, ExecutionTrace, String)>(
          BigInt.from(4203),
          PbtOptions(numTests: 200, seed: BigInt.from(4203)),
          (rng) => gen.sample(rng),
          (t) {
            final r = buildReport(t.$1, t.$2, t.$3);
            final lcov = toLcov(r);
            if (r.coveredLines.isEmpty) {
              return lcov.isEmpty;
            }
            // At most one SF: line and one terminator, whatever the path.
            if ('\nSF:'.allMatches(lcov).length > 1) {
              return false;
            }
            if ('\nend_of_record\n'.allMatches(lcov).length != 1) {
              return false;
            }
            // No raw carriage returns anywhere.
            return !lcov.contains('\r');
          },
        ),
      );
    });

    test('LF and LH agree with the report', () {
      final gen = _case();
      _check(
        'count agreement',
        checkProperty<(iir.IIRModule, ExecutionTrace, String)>(
          BigInt.from(4204),
          PbtOptions(numTests: 200, seed: BigInt.from(4204)),
          (rng) => gen.sample(rng),
          (t) {
            final r = buildReport(t.$1, t.$2, t.$3);
            final lcov = toLcov(r);
            if (r.coveredLines.isEmpty) {
              return lcov.isEmpty;
            }
            final lf = RegExp(r'LF:(\d+)').firstMatch(lcov)!.group(1);
            final lh = RegExp(r'LH:(\d+)').firstMatch(lcov)!.group(1);
            return lf == '${r.totalLinesCovered()}' &&
                lh == '${r.totalLinesCovered()}';
          },
        ),
      );
    });

    test('DA lines match the covered lines', () {
      final gen = _case();
      _check(
        'DA agreement',
        checkProperty<(iir.IIRModule, ExecutionTrace, String)>(
          BigInt.from(4205),
          PbtOptions(numTests: 200, seed: BigInt.from(4205)),
          (rng) => gen.sample(rng),
          (t) {
            final r = buildReport(t.$1, t.$2, t.$3);
            final lcov = toLcov(r);
            final da = <(int, int)>[];
            for (final line in lcov.split('\n')) {
              if (line.startsWith('DA:')) {
                final parts = line.substring(3).split(',');
                da.add((int.parse(parts[0]), int.parse(parts[1])));
              }
            }
            if (da.length != r.coveredLines.length) {
              return false;
            }
            for (var i = 0; i < da.length; i++) {
              if (da[i].$1 != r.coveredLines[i].line ||
                  da[i].$2 != r.coveredLines[i].iirHitCount) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
