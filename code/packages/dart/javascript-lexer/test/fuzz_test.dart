/// Hostile-input fuzz campaign for
/// `coding_adventures_javascript_lexer`, using the in-lane `fuzz`
/// package: raw bytes decode (malformed sequences become U+FFFD, like
/// any caller-supplied string) and drive [tokenizeJavascriptTyped]
/// across a rotating sample of editions. Only [LexerError] may
/// escape; every successful run must end in exactly one EOF with sane
/// monotonic positions and re-lex deterministically. Fixed seed, so
/// the campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_javascript_lexer/javascript_lexer.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  final version = EsVersion.values[input.length % EsVersion.values.length];
  cov.recordEdge(input.length % 64);
  late final List<Token> tokens;
  try {
    tokens = tokenizeJavascriptTyped(text, version);
  } on LexerError catch (e) {
    cov.recordEdge(100 + (e.line % 8));
    if (e.errorId.isEmpty || e.line < 1 || e.column < 1) {
      return const OutcomeCrash('model-divergence', ['error-shape']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
  }
  cov.recordEdge(200 + (tokens.length % 16));
  if (tokens.isEmpty || tokens.last.type != 'EOF') {
    return const OutcomeCrash('model-divergence', ['eof-shape']);
  }
  if (tokens.where((t) => t.type == 'EOF').length != 1) {
    return const OutcomeCrash('model-divergence', ['eof-count']);
  }
  var line = 1;
  var column = 1;
  for (final t in tokens) {
    if (t.line < 1 || t.column < 1) {
      return const OutcomeCrash('model-divergence', ['position-sanity']);
    }
    if (t.line < line || (t.line == line && t.column < column)) {
      return const OutcomeCrash('model-divergence', ['position-order']);
    }
    line = t.line;
    column = t.column;
  }
  final again = tokenizeJavascriptTyped(text, version);
  if (again.length != tokens.length) {
    return const OutcomeCrash('model-divergence', ['nondeterministic']);
  }
  for (var i = 0; i < tokens.length; i++) {
    if (again[i] != tokens[i]) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(
          utf8.encode('var foo = [23]\n-->[0];\nfoo(42, /re/g, `t\${x}`);\n')),
      Uint8List.fromList(
          utf8.encode('#!/usr/bin/env node\nlet s = "a"; /* c */ 10n / 2n;\n')),
      Uint8List.fromList(
          utf8.encode('a / b / c; x = `\${a.x} \${b ? c : d}`;\n')),
      Uint8List.fromList(utf8.encode('/// unterminated {{{\'\'\' ``` § €\n')),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(9110)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  });
}
