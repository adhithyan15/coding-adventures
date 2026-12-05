/// Hostile-input fuzz campaigns for the brainfuck lane over the
/// in-lane `fuzz` package. Loops are Turing-complete so execution is
/// fuzzed over loop-free sources only (always terminating); the full
/// pipeline (lex/parse/translate) is fuzzed over arbitrary hostile
/// text and must fail closed with engine errors. Fixed seeds.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_brainfuck/brainfuck.dart' as bf;
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:test/test.dart';

String lexFingerprint(String src) {
  try {
    final toks = bf.tokenizeBrainfuck(src);
    return toks.map((t) => '${t.type}:${t.value}').join(',');
  } on LexerError {
    return 'LEX-ERR';
  }
}

String parseFingerprint(String src) {
  try {
    final ast = bf.parseBrainfuck(src);
    String walk(ASTNode node) {
      final kids = <String>[];
      for (final child in node.children) {
        if (child is ASTNode) {
          kids.add(walk(child));
        } else if (child is Token) {
          kids.add('T${child.type}');
        }
      }
      return '${node.ruleName}(${kids.join(' ')})';
    }

    return walk(ast);
  } on LexerError {
    return 'LEX-ERR';
  } on GrammarParseError {
    return 'PARSE-ERR';
  }
}

String translateFingerprint(String src) {
  try {
    final code = bf.translate(src);
    return code.instructions.map((i) => '${i.opcode}:${i.operand}').join(',');
  } on FormatException {
    return 'FMT-ERR';
  }
}

FuzzOutcome pipelineTarget(Uint8List input, CoverageBitmap cov) {
  final src = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  cov.recordEdge(src.length % 64);
  try {
    final a =
        '${lexFingerprint(src)}|${parseFingerprint(src)}|${translateFingerprint(src)}';
    final b =
        '${lexFingerprint(src)}|${parseFingerprint(src)}|${translateFingerprint(src)}';
    cov.recordEdge(a.length % 64);
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    return const OutcomePass();
  } catch (_) {
    // Only engine errors may escape; anything else is a fail-closed
    // violation (the fingerprint helpers already catch the engine
    // errors, so reaching here means something unexpected escaped).
    return const OutcomeCrash('unexpected-throw', ['pipeline']);
  }
}

FuzzOutcome execTarget(Uint8List input, CoverageBitmap cov) {
  // Loop-free source alphabet: execution always terminates.
  const alphabet = ['>', '<', '+', '-', '.', ','];
  final sb = StringBuffer();
  for (var i = 0; i < input.length && i < 48; i++) {
    sb.write(alphabet[input[i] % alphabet.length]);
  }
  final src = sb.toString();
  cov.recordEdge(src.length % 32);
  try {
    String run() {
      final r = bf.executeBrainfuck(src, 'Hi!');
      return '${r.output}|${r.dp}|${r.steps}|${r.tape.take(8).join(',')}';
    }

    final a = run();
    final b = run();
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    return const OutcomePass();
  } catch (_) {
    // Loop-free execution over fixed input is total: any escape is a
    // fail-closed violation.
    return const OutcomeCrash('unexpected-throw', ['exec']);
  }
}

void main() {
  test('fuzz hostile pipeline inputs fail closed and stay consistent', () {
    final corpus = <Uint8List>[
      Uint8List.fromList('++[>+<-]'.codeUnits),
      Uint8List.fromList('[[['.codeUnits),
      Uint8List.fromList([255, 254, 253, 0, 1]),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(777), maxInputLen: 64),
      pipelineTarget,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(2000));
  });

  test('fuzz loop-free execution never throws and stays consistent', () {
    final corpus = <Uint8List>[
      Uint8List.fromList([0, 1, 2, 3, 4, 5]),
      Uint8List.fromList([5, 5, 5, 5]),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(778), maxInputLen: 48),
      execTarget,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(2000));
  });
}
