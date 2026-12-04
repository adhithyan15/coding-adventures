/// Hostile-input fuzz campaign for `coding_adventures_ruby_lexer`,
/// using the in-lane `fuzz` package: raw bytes decode (malformed
/// sequences become U+FFFD, like any caller-supplied string) and drive
/// [tokenizeRuby] plus [tokenizeRubyForVersion] under every era. Only
/// [RubyLexError] (past the source cap, which the campaign never
/// feeds) may escape; every successful run must end with `EOF` and
/// re-lex deterministically. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

bool tokensEqual(List<Token> a, List<Token> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i].type != b[i].type ||
        a[i].value != b[i].value ||
        a[i].line != b[i].line ||
        a[i].column != b[i].column) {
      return false;
    }
  }
  return true;
}

FuzzOutcome checkRun(List<Token> Function() lex, List<Token> Function() relex) {
  late final List<Token> tokens;
  try {
    tokens = lex();
  } on RubyLexError {
    return const OutcomePass();
  }
  if (tokens.isEmpty || tokens.last.type != TokenType.eof) {
    return const OutcomeCrash('model-divergence', ['eof-shape']);
  }
  if (!tokensEqual(relex(), tokens)) {
    return const OutcomeCrash('model-divergence', ['nondeterministic']);
  }
  return const OutcomePass();
}

int _eraCursor = 0;

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  var outcome = checkRun(() => tokenizeRuby(text), () => tokenizeRuby(text));
  if (outcome is! OutcomePass) return outcome;
  // Rotate eras across iterations: every era is covered ~130 times
  // over the campaign without rebuilding all 15 lexers per input.
  final era = eraVersions[_eraCursor % eraVersions.length];
  _eraCursor++;
  outcome = checkRun(() => tokenizeRubyForVersion(text, era),
      () => tokenizeRubyForVersion(text, era));
  if (outcome is! OutcomePass) return outcome;
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(utf8.encode('x = 1 + 2\nputs "hi #{x}"\n')),
      Uint8List.fromList(
          utf8.encode('x = <<EOF\nhello\nEOF\na&.b ->(x) { x }\n')),
      Uint8List.fromList(utf8.encode('{{{((()))}}}\n;;;---\n')),
      Uint8List.fromList(
          utf8.encode('%w[a b] %r{x} `cmd` __END__\n\x00\xff\n')),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(6210)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  });
}
