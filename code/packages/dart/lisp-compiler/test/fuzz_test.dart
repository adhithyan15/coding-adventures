/// Hostile-input fuzz campaign: hostile bytes decode (malformed
/// sequences become U+FFFD) and drive [compile]. Only [CompileError]
/// may escape; repeated compiles agree. Fixed seed, reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_lisp_compiler/lisp_compiler.dart';
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  String? first;
  for (var round = 0; round < 2; round++) {
    try {
      compile(text);
      if (round == 0) {
        first = null;
      } else if (first != null) {
        return const OutcomeCrash('model-divergence', ['nondeterministic']);
      }
    } on CompileError catch (e) {
      if (e.message.isEmpty) {
        return const OutcomeCrash('model-divergence', ['error-shape']);
      }
      if (round == 0) {
        first = e.message;
      } else if (first != e.message) {
        return const OutcomeCrash('model-divergence', ['nondeterministic']);
      }
    }
  }
  cov.recordEdge(first == null ? 200 : 100);
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(utf8.encode('(+ 1 2)')),
      Uint8List.fromList(utf8.encode(
          '(define fact (lambda (n) (cond ((eq n 0) 1) (t (* n (fact (- n 1)))))))')),
      Uint8List.fromList(utf8.encode('(lambda (x) x) (car (cons 1 2))')),
      Uint8List.fromList(utf8.encode('((((^^^^)))) "unterminated\n')),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(31107)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  });
}
