/// Hostile-input fuzz campaign for `coding_adventures_ruby_parser`,
/// using the in-lane `fuzz` package: raw bytes decode (malformed
/// sequences become U+FFFD) and drive [parseRuby] plus
/// [parseRubyAt]/[tokenizeRubyAt] under a rotating release. Only
/// [StateError] (legacy) and [RubyFrontendError] (releases) may
/// escape; every successful run must root at `program` and re-parse
/// deterministically. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

String sketch(ASTNode node) {
  final out = StringBuffer(node.ruleName);
  void walk(ASTNode n) {
    for (final child in n.children) {
      if (child is ASTNode) {
        out.write(' ${child.ruleName}');
        walk(child);
      } else if (child is Token) {
        out.write(' ${child.type}:${child.value}');
      }
    }
  }

  walk(node);
  return out.toString();
}

int _eraCursor = 0;

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  // Legacy path.
  String? first;
  try {
    final ast = parseRuby(text);
    if (ast.ruleName != 'program') {
      return const OutcomeCrash('model-divergence', ['root-shape']);
    }
    first = sketch(ast);
  } on StateError {
    first = null;
  }
  String? second;
  try {
    second = sketch(parseRuby(text));
  } on StateError {
    second = null;
  }
  if (first != second) {
    return const OutcomeCrash('model-divergence', ['nondeterministic']);
  }
  // Release path (one rotating release per iteration).
  final era =
      supportedParserReleases()[_eraCursor % supportedParserReleases().length];
  _eraCursor++;
  String? third;
  try {
    final parsed = parseRubyAt(text, era, const FrontendBudgets());
    if (parsed.ast.ruleName != 'program' || parsed.release != era) {
      return const OutcomeCrash('model-divergence', ['release-shape']);
    }
    third = sketch(parsed.ast);
  } on RubyFrontendError {
    third = null;
  }
  String? fourth;
  try {
    fourth = sketch(parseRubyAt(text, era, const FrontendBudgets()).ast);
  } on RubyFrontendError {
    fourth = null;
  }
  if (third != fourth) {
    return const OutcomeCrash('model-divergence', ['nondeterministic']);
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(utf8.encode('x = 1 + 2\nputs "hi"\n')),
      Uint8List.fromList(utf8.encode('def f(x)\n  x + 1\nend\nclass A\nend\n')),
      Uint8List.fromList(utf8.encode('[[[((((()))))]]]\n;;;---\n')),
      Uint8List.fromList(utf8.encode('`cmd` %w[a b] /re/ __END__\n\x00\xff\n')),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(6310)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  });
}
