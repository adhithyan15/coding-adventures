/// Property tests for `coding_adventures_q_parser`, using the
/// in-lane `pbt` package: the failure vocabulary over hostile text,
/// the root shape, determinism, all three recursion-shape depth
/// boundaries, positions, valid-program parsing, error shapes, and
/// API agreement — all with fixed seeds.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_q_parser/q_parser.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<int> smallInt(int lo, int hi) =>
    Gen.integer(BigInt.from(lo), BigInt.from(hi)).map((i) => i.toInt());

/// Q-dense hostile text: every grammar sigil and verb plus
/// whitespace, comments, and out-of-alphabet noise.
Gen<String> hostileQ(int minLen, int maxLen) {
  const pieces = [
    '(',
    ')',
    '{',
    '}',
    '[',
    ']',
    ':',
    ';',
    ',',
    '+',
    '-',
    '*',
    '%',
    '!',
    '#',
    '_',
    '&',
    '|',
    '~',
    '=',
    '<',
    '>',
    '<=',
    '>=',
    '<>',
    '/',
    '\\',
    "'",
    'f',
    'x',
    '0',
    '5',
    '"',
    '\n',
    '\r',
    ' ',
    '\t',
    '@',
    '`',
    r'$',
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

String nestedParenSource(int n) => '${'(' * n}5${')' * n}\n';
String flatChainSource(int n) => '1${'+1' * n}\n';
String nestedFunclitSource(int n) => '${'{' * n}5${'}' * n}\n';

void main() {
  group('properties', () {
    test('parse fails closed with engine errors only', () {
      check(
        'closed-vocabulary',
        checkProperty<String>(
          BigInt.from(5521),
          PbtOptions(numTests: 400, seed: BigInt.from(5521)),
          (rng) => hostileQ(0, 60).sample(rng),
          (input) {
            try {
              parseQ(input);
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
          BigInt.from(5522),
          PbtOptions(numTests: 400, seed: BigInt.from(5522)),
          (rng) => hostileQ(0, 60).sample(rng),
          (input) {
            final ast = tryParseQ(input);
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
          BigInt.from(5523),
          PbtOptions(numTests: 200, seed: BigInt.from(5523)),
          (rng) => hostileQ(0, 60).sample(rng),
          (input) {
            final a = tryParseQ(input);
            final b = tryParseQ(input);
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
          BigInt.from(5524),
          PbtOptions(numTests: 400, seed: BigInt.from(5524)),
          (rng) => hostileQ(0, 60).sample(rng),
          (input) {
            final ast = tryParseQ(input);
            if (ast == null) return true;
            for (final t in treeTokens(ast)) {
              if (t.line < 1 || t.column < 1) return false;
            }
            return true;
          },
        ),
      );
    });

    test('all three shape boundaries match the reference', () {
      check(
        'depth-boundaries',
        checkProperty<int>(
          BigInt.from(5525),
          PbtOptions(numTests: 60, seed: BigInt.from(5525)),
          (rng) => smallInt(0, 2).sample(rng),
          (shape) {
            // Trip points re-measured on this engine via scratch
            // binary-search probes, all identical to the reference:
            // parens 14, flat chain 27, function literals 5.
            switch (shape) {
              case 0:
                return tryParseQ(nestedParenSource(13)) != null &&
                    tryParseQ(nestedParenSource(14)) == null;
              case 1:
                return tryParseQ(flatChainSource(26)) != null &&
                    tryParseQ(flatChainSource(27)) == null;
              default:
                return tryParseQ(nestedFunclitSource(4)) != null &&
                    tryParseQ(nestedFunclitSource(5)) == null;
            }
          },
        ),
      );
    });

    test('valid programs always parse', () {
      check(
        'valid-corpus',
        checkProperty<int>(
          BigInt.from(5526),
          PbtOptions(numTests: 100, seed: BigInt.from(5526)),
          (rng) => smallInt(0, 9).sample(rng),
          (index) {
            const programs = [
              '5\n',
              '1 2 3\n',
              'x:5\n',
              '2*3+4\n',
              '+/x\n',
              '(2;3)\n',
              '{[x;y] x+y}\n',
              'f:{x+1}\nf 5\n',
              'x:1\ny:2\nx+y\n',
              '/ just a comment\n\nx:1\n',
            ];
            return tryParseQ(programs[index]) != null;
          },
        ),
      );
    });

    test('failures carry positioned, non-empty errors', () {
      check(
        'error-shape',
        checkProperty<String>(
          BigInt.from(5527),
          PbtOptions(numTests: 400, seed: BigInt.from(5527)),
          (rng) => hostileQ(0, 60).sample(rng),
          (input) {
            try {
              parseQ(input);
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
          BigInt.from(5528),
          PbtOptions(numTests: 400, seed: BigInt.from(5528)),
          (rng) => hostileQ(0, 60).sample(rng),
          (input) {
            final soft = tryParseQ(input);
            try {
              final hard = parseQ(input);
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
