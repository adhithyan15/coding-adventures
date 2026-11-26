/// Property tests for `coding_adventures_flow_matic_parser`,
/// using the in-lane `pbt` package: the failure vocabulary over
/// hostile text, the root shape, determinism, breadth behavior,
/// positions, valid-program parsing, error shapes, and API agreement
/// — all with fixed seeds. (This grammar has no recursive shape, so
/// there is no depth boundary to pin; breadth costs no rule-frame
/// depth.)
library;

import 'package:coding_adventures_flow_matic_parser/flow_matic_parser.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<int> smallInt(int lo, int hi) =>
    Gen.integer(BigInt.from(lo), BigInt.from(hi)).map((i) => i.toInt());

/// FLOW-MATIC-dense hostile text: operation numbers, clause
/// keywords, field spellings, and terminators plus whitespace and
/// out-of-alphabet noise.
Gen<String> hostileFlowMatic(int minLen, int maxLen) {
  const pieces = [
    '(0)',
    '(16)',
    '(END)',
    'INPUT',
    'OUTPUT',
    'HSP',
    'COMPARE',
    'WITH',
    'IF',
    'OTHERWISE',
    'GO TO OPERATION',
    'TRANSFER',
    'MOVE',
    'TO',
    'JUMP',
    'READ-ITEM',
    'WRITE-ITEM',
    'TEST',
    'AGAINST',
    'REWIND',
    'CLOSE-OUT FILES',
    'STOP',
    'END OF DATA',
    'GREATER',
    'EQUAL',
    'FILE-A',
    'PRODUCT-NO',
    '(A)',
    ';',
    '.',
    '0',
    '2',
    ' ',
    '\n',
    '\r',
    '\t',
    '@',
    '`',
    '\\',
    'é',
    '🎉',
  ];
  return Gen.list(minLen, maxLen, smallInt(0, pieces.length - 1))
      .map((idx) => idx.map((i) => pieces[i]).join());
}

/// Every token in [node], in tree order.
List<Token> treeTokens(ASTNode node) {
  final out = <Token>[];
  void walk(Object current) {
    if (current is Token) {
      out.add(current);
    } else if (current is ASTNode) {
      for (final child in current.children) {
        walk(child);
      }
    }
  }

  walk(node);
  return out;
}

int countRule(ASTNode node, String target) {
  var here = node.ruleName == target ? 1 : 0;
  for (final c in node.children) {
    if (c is ASTNode) here += countRule(c, target);
  }
  return here;
}

void main() {
  group('properties', () {
    test('parse fails closed with engine errors only', () {
      check(
        'closed-vocabulary',
        checkProperty<String>(
          BigInt.from(5561),
          PbtOptions(numTests: 400, seed: BigInt.from(5561)),
          (rng) => hostileFlowMatic(0, 40).sample(rng),
          (input) {
            try {
              parseFlowMatic(input);
            } on LexerError {
              return true;
            } on GrammarParseError {
              return true;
            }
            return true;
          },
        ),
      );
    });

    test('successful parses root at program', () {
      check(
        'root-shape',
        checkProperty<String>(
          BigInt.from(5562),
          PbtOptions(numTests: 400, seed: BigInt.from(5562)),
          (rng) => hostileFlowMatic(0, 40).sample(rng),
          (input) {
            final ast = tryParseFlowMatic(input);
            if (ast == null) return true;
            return ast.ruleName == 'program';
          },
        ),
      );
    });

    test('parse is deterministic', () {
      check(
        'determinism',
        checkProperty<String>(
          BigInt.from(5563),
          PbtOptions(numTests: 200, seed: BigInt.from(5563)),
          (rng) => hostileFlowMatic(0, 40).sample(rng),
          (input) {
            final a = tryParseFlowMatic(input);
            final b = tryParseFlowMatic(input);
            if (a == null || b == null) return a == null && b == null;
            return a == b;
          },
        ),
      );
    });

    test('tree tokens keep sane positions', () {
      check(
        'positions',
        checkProperty<String>(
          BigInt.from(5564),
          PbtOptions(numTests: 400, seed: BigInt.from(5564)),
          (rng) => hostileFlowMatic(0, 40).sample(rng),
          (input) {
            final ast = tryParseFlowMatic(input);
            if (ast == null) return true;
            for (final t in treeTokens(ast)) {
              if (t.line < 1 || t.column < 1) return false;
            }
            return true;
          },
        ),
      );
    });

    test('statement breadth never trips the cap', () {
      check(
        'breadth-scales',
        checkProperty<int>(
          BigInt.from(5565),
          PbtOptions(numTests: 20, seed: BigInt.from(5565)),
          (rng) => smallInt(0, 300).sample(rng),
          (count) {
            // `{statement}` loops rather than recurses: any number
            // of flat statements parses, each contributing exactly
            // one `statement` node.
            final buf = StringBuffer();
            for (var i = 0; i < count; i++) {
              buf.write('($i) STOP .\n');
            }
            final ast = tryParseFlowMatic(buf.toString());
            if (ast == null) return false;
            return countRule(ast, 'statement') == count;
          },
        ),
      );
    });

    test('valid programs always parse', () {
      check(
        'valid-corpus',
        checkProperty<int>(
          BigInt.from(5566),
          PbtOptions(numTests: 100, seed: BigInt.from(5566)),
          (rng) => smallInt(0, 9).sample(rng),
          (index) {
            const programs = [
              '',
              '(2) TRANSFER A TO D .',
              '(0) INPUT INVENTORY FILE-A PRICE FILE-B ; HSP D .',
              '(1) COMPARE PRODUCT-NO (A) WITH PRODUCT-NO (B) .',
              '(4) JUMP TO OPERATION 8 .',
              '(8) READ-ITEM A ; IF END OF DATA GO TO OPERATION 14 .',
              '(14) TEST PRODUCT-NO (B) AGAINST ZZZZZZZZZZZZ .',
              '(16) CLOSE-OUT FILES C ; D .',
              '(17) STOP . (END)',
              '(6) MOVE UNIT-PRICE (B) TO UNIT-PRICE (C) .',
            ];
            return tryParseFlowMatic(programs[index]) != null;
          },
        ),
      );
    });

    test('failures carry positioned, non-empty errors', () {
      check(
        'error-shape',
        checkProperty<String>(
          BigInt.from(5567),
          PbtOptions(numTests: 400, seed: BigInt.from(5567)),
          (rng) => hostileFlowMatic(0, 40).sample(rng),
          (input) {
            try {
              parseFlowMatic(input);
              return true;
            } on LexerError catch (e) {
              return e.errorId.isNotEmpty && e.line >= 1 && e.column >= 1;
            } on GrammarParseError catch (e) {
              if (e.message.isEmpty) return false;
              final token = e.token;
              if (token == null) return true;
              return token.line >= 1 && token.column >= 1;
            }
          },
        ),
      );
    });

    test('nullable API agrees with the throwing API', () {
      check(
        'api-agreement',
        checkProperty<String>(
          BigInt.from(5568),
          PbtOptions(numTests: 400, seed: BigInt.from(5568)),
          (rng) => hostileFlowMatic(0, 40).sample(rng),
          (input) {
            final soft = tryParseFlowMatic(input);
            try {
              final hard = parseFlowMatic(input);
              if (soft == null) return false;
              if (soft != hard) return false;
            } on LexerError {
              if (soft != null) return false;
            } on GrammarParseError {
              if (soft != null) return false;
            }
            return true;
          },
        ),
      );
    });
  });
}
