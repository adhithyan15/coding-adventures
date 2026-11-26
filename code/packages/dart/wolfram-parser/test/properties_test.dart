/// Property tests for `coding_adventures_wolfram_parser`, using
/// the in-lane `pbt` package: the failure vocabulary over hostile
/// text, the root shape, determinism, the nesting boundary,
/// positions, valid-program parsing, error shapes, and API agreement
/// — all with fixed seeds.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_wolfram_parser/wolfram_parser.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<int> smallInt(int lo, int hi) =>
    Gen.integer(BigInt.from(lo), BigInt.from(hi)).map((i) => i.toInt());

/// Wolfram-dense hostile text: every grammar sigil and head plus
/// whitespace and out-of-alphabet noise.
Gen<String> hostileWolfram(int minLen, int maxLen) {
  const pieces = [
    '(',
    ')',
    '[',
    ']',
    '{',
    '}',
    '[[',
    ']]',
    '+',
    '-',
    '*',
    '/',
    '^',
    '=',
    ':=',
    '->',
    ':>',
    '/.',
    '//.',
    '/@',
    '@@',
    '|',
    '||',
    '/;',
    '?',
    '&&',
    '!',
    '&',
    '#',
    '##',
    ',',
    ';',
    'Sin',
    'x',
    'f',
    '0',
    '1',
    '_',
    '"',
    "'",
    '\n',
    '\r',
    ' ',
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

void main() {
  group('properties', () {
    test('parse fails closed with engine errors only', () {
      check(
        'closed-vocabulary',
        checkProperty<String>(
          BigInt.from(5531),
          PbtOptions(numTests: 400, seed: BigInt.from(5531)),
          (rng) => hostileWolfram(0, 60).sample(rng),
          (input) {
            try {
              parseWolfram(input);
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
          BigInt.from(5532),
          PbtOptions(numTests: 400, seed: BigInt.from(5532)),
          (rng) => hostileWolfram(0, 60).sample(rng),
          (input) {
            final ast = tryParseWolfram(input);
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
          BigInt.from(5533),
          PbtOptions(numTests: 200, seed: BigInt.from(5533)),
          (rng) => hostileWolfram(0, 60).sample(rng),
          (input) {
            final a = tryParseWolfram(input);
            final b = tryParseWolfram(input);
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
          BigInt.from(5534),
          PbtOptions(numTests: 400, seed: BigInt.from(5534)),
          (rng) => hostileWolfram(0, 60).sample(rng),
          (input) {
            final ast = tryParseWolfram(input);
            if (ast == null) return true;
            for (final t in treeTokens(ast)) {
              if (t.line < 1 || t.column < 1) return false;
            }
            return true;
          },
        ),
      );
    });

    test('nesting boundary is exactly sixty-three levels', () {
      check(
        'depth-boundary',
        checkProperty<int>(
          BigInt.from(5535),
          PbtOptions(numTests: 60, seed: BigInt.from(5535)),
          (rng) => smallInt(0, 90).sample(rng),
          (depth) {
            // Measured on this engine at the Dart-calibrated cap of
            // 1300 (NOT the reference's 2000/98 — see maxRuleDepth):
            // 63 parses, 64 trips.
            final src = '${'(' * depth}0${')' * depth}\n';
            return (tryParseWolfram(src) != null) == (depth <= 63);
          },
        ),
      );
    });

    test('valid programs always parse', () {
      check(
        'valid-corpus',
        checkProperty<int>(
          BigInt.from(5536),
          PbtOptions(numTests: 100, seed: BigInt.from(5536)),
          (rng) => smallInt(0, 9).sample(rng),
          (index) {
            const programs = [
              '1\n',
              'Sin[x]\n',
              'f[x_] := x^2\n',
              'x + 2*y^3\n',
              'x /. a -> b\n',
              '{a, b, c}\n',
              'f /@ x\n',
              'x[[2]]\n',
              'a | b /; t\n',
              '#^2 &\n',
            ];
            return tryParseWolfram(programs[index]) != null;
          },
        ),
      );
    });

    test('failures carry positioned, non-empty errors', () {
      check(
        'error-shape',
        checkProperty<String>(
          BigInt.from(5537),
          PbtOptions(numTests: 400, seed: BigInt.from(5537)),
          (rng) => hostileWolfram(0, 60).sample(rng),
          (input) {
            try {
              parseWolfram(input);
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
          BigInt.from(5538),
          PbtOptions(numTests: 400, seed: BigInt.from(5538)),
          (rng) => hostileWolfram(0, 60).sample(rng),
          (input) {
            final soft = tryParseWolfram(input);
            try {
              final hard = parseWolfram(input);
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
