/// Hostile-input fuzz campaign for `coding_adventures_twig_parser`,
/// using the in-lane `fuzz` package: raw bytes decode (malformed
/// sequences become U+FFFD, like any caller-supplied string) and drive
/// [parseTwig]. Only [TwigParseError] may escape; every successful run
/// must agree with the nullable twin and re-parse deterministically.
/// Fixed seed, so the campaign reproduces exactly.
///
/// Stack safety by construction (no crash-oracle needed for depth):
/// the 64-paren pre-scan refuses deep nesting before the grammar
/// parser runs; successful parses sit under the 120-rule cap, which
/// the extractor walks at ~4 frames per level — far below its own
/// 256 cap. Type annotations restart extraction at depth 0 and are
/// themselves paren-capped. No generalised input can recurse past a
/// few hundred frames.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_twig_parser/twig_parser.dart';
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  late final Program program;
  try {
    program = parseTwig(text);
  } on TwigParseError catch (e) {
    cov.recordEdge(100 + (e.message.length % 8));
    if (e.message.isEmpty || e.line < 1 || e.column < 1) {
      return const OutcomeCrash('model-divergence', ['error-shape']);
    }
    if (tryParseTwig(text) != null) {
      return const OutcomeCrash('model-divergence', ['api-disagree']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
  }
  cov.recordEdge(200 + (program.forms.length % 16));
  final soft = tryParseTwig(text);
  if (soft == null || soft != program) {
    return const OutcomeCrash('model-divergence', ['twin-disagree']);
  }
  final again = parseTwig(text);
  if (again != program) {
    return const OutcomeCrash('model-divergence', ['nondeterministic']);
  }
  // Declaration emission is total: it must never throw on a parsed
  // program, whatever hostile shape the fuzzer built.
  try {
    emitTypeDeclarations(program);
  } catch (e) {
    return OutcomeCrash('emit-threw', [e.runtimeType.toString()]);
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(utf8.encode('(define (fact n) (if (= n 0) 1 '
          '(* n (fact (- n 1))))) (fact 5)\n')),
      Uint8List.fromList(utf8
          .encode("(module m (typed strict)) (type T (fn (a) (Int 0 a))) 'sym "
              '(match x ((A v) v) (_ nil)) (let* ((a 1)) a)\n')),
      Uint8List.fromList(
          utf8.encode('(((([[5]])))) \'\'\' ::: -> ->> "unclosed @ € ~\n')),
      Uint8List.fromList(utf8.encode('"esc \\n \\t \\" \\\\ \\q" ;comment\n')),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(9010)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  });
}
