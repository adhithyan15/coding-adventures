/// Hostile-input fuzz campaign for `coding_adventures_dot_lexer`,
/// using the in-lane `fuzz` package: raw bytes decode (malformed
/// sequences become U+FFFD, like any caller-supplied string) and
/// drive [tokenise]. The lexer is total — nothing may escape — and
/// every run must end with the EOF sentinel and re-lex
/// deterministically. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_dot_lexer/dot_lexer.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  late final DotLexResult result;
  try {
    result = tokenise(text);
  } catch (e) {
    return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
  }
  cov.recordEdge(100 + (result.tokens.length % 16));
  cov.recordEdge(120 + (result.errors.length % 8));
  if (result.tokens.isEmpty || result.tokens.last.kind != DotTokenKind.eof) {
    return const OutcomeCrash('model-divergence', ['eof-shape']);
  }
  late final DotLexResult again;
  try {
    again = tokenise(text);
  } catch (e) {
    return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
  }
  if (again.tokens.length != result.tokens.length ||
      again.errors.length != result.errors.length) {
    return const OutcomeCrash('model-divergence', ['nondeterministic']);
  }
  for (var i = 0; i < result.tokens.length; i++) {
    if (again.tokens[i] != result.tokens[i]) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes never throw and stay consistent', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(utf8.encode('digraph G { A -> B [label="e"]; }\n')),
      Uint8List.fromList(
          utf8.encode('graph { a -- b; /* block */ // line\n}\n')),
      Uint8List.fromList(utf8.encode('strict digraph { n [l=<<b>x</b>>]; }\n')),
      Uint8List.fromList(utf8.encode('unterminated "string and /* comment\n')),
      Uint8List.fromList(utf8.encode('/// weird {{{ \'\'\' ``` § €\n')),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(9410)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  }, timeout: const Timeout(Duration(minutes: 10)));
}
