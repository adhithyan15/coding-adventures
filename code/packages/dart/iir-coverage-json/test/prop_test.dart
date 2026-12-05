/// Property tests for `coding_adventures_iir_coverage_json`,
/// using the in-lane `pbt` package: determinism, schema validity
/// via a real JSON parse, compactness, path round-trips, and
/// report agreement — all with fixed seeds.
library;

import 'dart:convert';

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_coverage/iir_coverage.dart';
import 'package:coding_adventures_iir_coverage_json/iir_coverage_json.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<BigInt> _smallInt() => Gen.integer(BigInt.zero, BigInt.from(12));

/// Path segments: safe atoms plus hostile scalars (no surrogates —
/// outside the contract on both sides).
Gen<String> _path() => Gen.list(0, 4, Gen.integer(BigInt.zero, BigInt.from(9)))
    .map((cs) => cs.map((c) {
          switch (c.toInt()) {
            case 0:
              return '"';
            case 1:
              return '\\';
            case 2:
              return '\n';
            case 3:
              return '\x07';
            case 4:
              return '漢';
            case 5:
              return '🦀';
            case 6:
              return '\x00';
            case 7:
              return '\x1f';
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
    test('toJson is deterministic', () {
      final gen = _case();
      _check(
        'json determinism',
        checkProperty<(iir.IIRModule, ExecutionTrace, String)>(
          BigInt.from(4101),
          PbtOptions(numTests: 200, seed: BigInt.from(4101)),
          (rng) => gen.sample(rng),
          (t) {
            final r = buildReport(t.$1, t.$2, t.$3);
            return toJson(r) == toJson(r);
          },
        ),
      );
    });

    test('output parses and honors the schema', () {
      final gen = _case();
      _check(
        'schema validity',
        checkProperty<(iir.IIRModule, ExecutionTrace, String)>(
          BigInt.from(4102),
          PbtOptions(numTests: 200, seed: BigInt.from(4102)),
          (rng) => gen.sample(rng),
          (t) {
            final r = buildReport(t.$1, t.$2, t.$3);
            final doc = jsonDecode(toJson(r)) as Map<String, dynamic>;
            if (doc['schema_version'] != 1) {
              return false;
            }
            final files = doc['files'] as List<dynamic>;
            var prevPath = '';
            for (final f in files) {
              final fm = f as Map<String, dynamic>;
              final path = fm['path'] as String;
              if (path.compareTo(prevPath) < 0) {
                return false;
              }
              prevPath = path;
              final lines = fm['lines'] as List<dynamic>;
              if (fm['lines_found'] != lines.length) {
                return false;
              }
              var hit = 0;
              var prevLine = -1;
              for (final l in lines) {
                final lm = l as Map<String, dynamic>;
                final line = lm['line'] as int;
                if (line <= prevLine) {
                  return false;
                }
                prevLine = line;
                if ((lm['iir_hit_count'] as int) > 0) {
                  hit++;
                }
              }
              if (fm['lines_hit'] != hit) {
                return false;
              }
            }
            return files.length == r.files().length;
          },
        ),
      );
    });

    test('output is compact', () {
      final gen = _case();
      _check(
        'compactness',
        checkProperty<(iir.IIRModule, ExecutionTrace, String)>(
          BigInt.from(4103),
          PbtOptions(numTests: 200, seed: BigInt.from(4103)),
          (rng) => gen.sample(rng),
          (t) {
            final json = toJson(buildReport(t.$1, t.$2, t.$3));
            return !json.contains(': ') && !json.contains(', ');
          },
        ),
      );
    });

    test('paths round-trip through JSON', () {
      final gen = _case();
      _check(
        'path round-trip',
        checkProperty<(iir.IIRModule, ExecutionTrace, String)>(
          BigInt.from(4104),
          PbtOptions(numTests: 200, seed: BigInt.from(4104)),
          (rng) => gen.sample(rng),
          (t) {
            final r = buildReport(t.$1, t.$2, t.$3);
            final doc = jsonDecode(toJson(r)) as Map<String, dynamic>;
            final files = doc['files'] as List<dynamic>;
            if (r.coveredLines.isEmpty) {
              return files.isEmpty;
            }
            // Single-file v1: the one path decodes to the input.
            return files.length == 1 &&
                (files[0] as Map<String, dynamic>)['path'] == t.$3;
          },
        ),
      );
    });

    test('decoded lines match the report', () {
      final gen = _case();
      _check(
        'report agreement',
        checkProperty<(iir.IIRModule, ExecutionTrace, String)>(
          BigInt.from(4105),
          PbtOptions(numTests: 200, seed: BigInt.from(4105)),
          (rng) => gen.sample(rng),
          (t) {
            final r = buildReport(t.$1, t.$2, t.$3);
            final doc = jsonDecode(toJson(r)) as Map<String, dynamic>;
            final files = doc['files'] as List<dynamic>;
            final decoded = <(int, int)>[];
            for (final f in files) {
              for (final l
                  in (f as Map<String, dynamic>)['lines'] as List<dynamic>) {
                final lm = l as Map<String, dynamic>;
                decoded.add((lm['line'] as int, lm['iir_hit_count'] as int));
              }
            }
            if (decoded.length != r.coveredLines.length) {
              return false;
            }
            for (var i = 0; i < decoded.length; i++) {
              if (decoded[i].$1 != r.coveredLines[i].line ||
                  decoded[i].$2 != r.coveredLines[i].iirHitCount) {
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
