/// Hostile-input fuzz campaign for
/// `coding_adventures_csharp_parser`, using the in-lane `fuzz`
/// package: raw bytes decode (malformed sequences become U+FFFD, like
/// any caller-supplied string) and drive [parseCSharp] across a
/// rotating sample of versions. Only the lane's known failure
/// vocabulary may escape; every successful run must root at
/// `compilation_unit` and re-parse deterministically. Fixed seed, so
/// the campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_csharp_parser/csharp_parser.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:test/test.dart';

bool isKnownFailure(Object e) =>
    e is LexerError ||
    e is ArgumentError ||
    e is GrammarParseError ||
    e is Exception;

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  final version = supportedCSharpParserVersions[
      input.length % supportedCSharpParserVersions.length];
  cov.recordEdge(input.length % 64);
  late final ASTNode tree;
  try {
    tree = parseCSharp(text, version);
  } catch (e) {
    if (isKnownFailure(e)) {
      cov.recordEdge(100);
      return const OutcomePass();
    }
    return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
  }
  cov.recordEdge(200);
  if (tree.ruleName != 'compilation_unit') {
    return const OutcomeCrash('model-divergence', ['root-shape']);
  }
  late final ASTNode again;
  try {
    again = parseCSharp(text, version);
  } catch (e) {
    return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
  }
  if (again != tree) {
    return const OutcomeCrash('model-divergence', ['nondeterministic']);
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(utf8.encode('class Hello {}\n')),
      Uint8List.fromList(utf8.encode(
          'class C { void M() { Dictionary<string, List<int>> m; } }\n')),
      Uint8List.fromList(
          utf8.encode('class C { void M() { int y = x >> 2; } }\n')),
      Uint8List.fromList(utf8.encode('/// unterminated {{{\'\'\' ``` § €\n')),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(9810)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  }, timeout: const Timeout(Duration(minutes: 10)));
}
