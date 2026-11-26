/// Hostile-input fuzz campaign for
/// `coding_adventures_haskell_parser`, using the in-lane `fuzz`
/// package: raw bytes decode (malformed sequences become U+FFFD, like
/// any caller-supplied string) and drive [parseHaskell] across a
/// rotating sample of versions. Only [LexerError], [ArgumentError],
/// and [GrammarParseError] may escape; every successful run must
/// root at `file` and re-parse deterministically. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_haskell_parser/haskell_parser.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  final version = supportedHaskellParserVersions[
      input.length % supportedHaskellParserVersions.length];
  cov.recordEdge(input.length % 64);
  late final ASTNode tree;
  try {
    tree = parseHaskell(text, version);
  } on LexerError catch (e) {
    cov.recordEdge(100 + (e.line % 8));
    if (e.errorId.isEmpty || e.line < 1 || e.column < 1) {
      return const OutcomeCrash('model-divergence', ['error-shape']);
    }
    return const OutcomePass();
  } on ArgumentError {
    cov.recordEdge(108);
    return const OutcomePass();
  } on GrammarParseError {
    cov.recordEdge(109);
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
  }
  cov.recordEdge(200);
  if (tree.ruleName != 'file') {
    return const OutcomeCrash('model-divergence', ['root-shape']);
  }
  late final ASTNode again;
  try {
    again = parseHaskell(text, version);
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
      Uint8List.fromList(utf8.encode('x\n')),
      Uint8List.fromList(
          utf8.encode('module Main where\nmain = putStrLn "hi"\n')),
      Uint8List.fromList(
          utf8.encode('f :: Int -> Int\nf x = case x of\n  0 -> 1\n')),
      Uint8List.fromList(utf8.encode('/// unterminated {{{\'\'\' ``` § €\n')),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(9610)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  }, timeout: const Timeout(Duration(minutes: 10)));
}
