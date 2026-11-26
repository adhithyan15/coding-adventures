/// Property tests for `coding_adventures_scilab_parser`, using the
/// in-lane `pbt` package: the failure vocabulary over hostile text,
/// the root shape, determinism, all seven recursion-shape depth
/// boundaries, positions, valid-program parsing, error shapes, and
/// API agreement — all with fixed seeds.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_scilab_parser/scilab_parser.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<int> smallInt(int lo, int hi) =>
    Gen.integer(BigInt.from(lo), BigInt.from(hi)).map((i) => i.toInt());

/// Scilab-dense hostile text: every grammar sigil and keyword plus
/// whitespace and out-of-alphabet noise.
Gen<String> hostileScilab(int minLen, int maxLen) {
  const pieces = [
    '(',
    ')',
    '[',
    ']',
    '{',
    '}',
    '=',
    '==',
    '~=',
    '<>',
    '<',
    '>',
    '<=',
    '>=',
    '+',
    '-',
    '*',
    '.*',
    './',
    '.^',
    '.\\',
    '/',
    '^',
    '&',
    '|',
    '&&',
    '||',
    ':',
    ',',
    ';',
    '.',
    'if',
    'then',
    'elseif',
    'else',
    'end',
    'select',
    'case',
    'while',
    'do',
    'endwhile',
    'for',
    'break',
    'continue',
    'function',
    'endfunction',
    'return',
    'disp',
    'x',
    'A',
    '0',
    '5',
    '%pi',
    "'",
    '"',
    r'$',
    '\n',
    '\r',
    ' ',
    '\t',
    '_',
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

String nestedParenSource(int n) => 'r = ${'(' * n}5${')' * n}\n';
String powerChainSource(int n) => 'r = 1${'^1' * n}\n';

String nestedIfSource(int n) {
  final buf = StringBuffer();
  for (var i = 0; i < n; i++) {
    buf.write('if 1 then ');
  }
  buf.write('5');
  for (var i = 0; i < n; i++) {
    buf.write(' end');
  }
  buf.write('\n');
  return buf.toString();
}

String nestedMatrixSource(int n) => 'r = ${'[' * n}5${']' * n}\n';
String assignmentChainSource(int n) => 'r${'=r' * n}\n';
String nestedCallSource(int n) => 'r = ${'f(' * n}5${')' * n}\n';
String unaryPrefixChainSource(int n) => 'r = ${'-' * n}5\n';

void main() {
  group('properties', () {
    test('parse fails closed with engine errors only', () {
      check(
        'closed-vocabulary',
        checkProperty<String>(
          BigInt.from(5541),
          PbtOptions(numTests: 400, seed: BigInt.from(5541)),
          (rng) => hostileScilab(0, 60).sample(rng),
          (input) {
            try {
              parseScilab(input);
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
          BigInt.from(5542),
          PbtOptions(numTests: 400, seed: BigInt.from(5542)),
          (rng) => hostileScilab(0, 60).sample(rng),
          (input) {
            final ast = tryParseScilab(input);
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
          BigInt.from(5543),
          PbtOptions(numTests: 200, seed: BigInt.from(5543)),
          (rng) => hostileScilab(0, 60).sample(rng),
          (input) {
            final a = tryParseScilab(input);
            final b = tryParseScilab(input);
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
          BigInt.from(5544),
          PbtOptions(numTests: 400, seed: BigInt.from(5544)),
          (rng) => hostileScilab(0, 60).sample(rng),
          (input) {
            final ast = tryParseScilab(input);
            if (ast == null) return true;
            for (final t in treeTokens(ast)) {
              if (t.line < 1 || t.column < 1) return false;
            }
            return true;
          },
        ),
      );
    });

    test('all seven shape boundaries match the reference', () {
      check(
        'depth-boundaries',
        checkProperty<int>(
          BigInt.from(5545),
          PbtOptions(numTests: 70, seed: BigInt.from(5545)),
          (rng) => smallInt(0, 6).sample(rng),
          (shape) {
            // Trip points re-measured on this engine via scratch
            // binary-search probes, all identical to the reference:
            // parens 8, power 54, if 28, matrix 7, assign 109,
            // calls 7, unary 108.
            switch (shape) {
              case 0:
                return tryParseScilab(nestedParenSource(7)) != null &&
                    tryParseScilab(nestedParenSource(8)) == null;
              case 1:
                return tryParseScilab(powerChainSource(53)) != null &&
                    tryParseScilab(powerChainSource(54)) == null;
              case 2:
                return tryParseScilab(nestedIfSource(27)) != null &&
                    tryParseScilab(nestedIfSource(28)) == null;
              case 3:
                return tryParseScilab(nestedMatrixSource(6)) != null &&
                    tryParseScilab(nestedMatrixSource(7)) == null;
              case 4:
                return tryParseScilab(assignmentChainSource(108)) != null &&
                    tryParseScilab(assignmentChainSource(109)) == null;
              case 5:
                return tryParseScilab(nestedCallSource(6)) != null &&
                    tryParseScilab(nestedCallSource(7)) == null;
              default:
                return tryParseScilab(unaryPrefixChainSource(107)) != null &&
                    tryParseScilab(unaryPrefixChainSource(108)) == null;
            }
          },
        ),
      );
    });

    test('valid programs always parse', () {
      check(
        'valid-corpus',
        checkProperty<int>(
          BigInt.from(5546),
          PbtOptions(numTests: 100, seed: BigInt.from(5546)),
          (rng) => smallInt(0, 9).sample(rng),
          (index) {
            const programs = [
              'x = 5\n',
              'if x then y = 1\nend\n',
              'for i = 1:10 do y = i, end\n',
              'function y = f(x)\n y = x * 2\nendfunction\n',
              'r = a + b * c\n',
              'r = A(\$)\n',
              'r = %pi * 2\n',
              'A = [1 2; 3 4]\n',
              'c = {1, 2, 3}\n',
              'r = 1:2:10\n',
            ];
            return tryParseScilab(programs[index]) != null;
          },
        ),
      );
    });

    test('failures carry positioned, non-empty errors', () {
      check(
        'error-shape',
        checkProperty<String>(
          BigInt.from(5547),
          PbtOptions(numTests: 400, seed: BigInt.from(5547)),
          (rng) => hostileScilab(0, 60).sample(rng),
          (input) {
            try {
              parseScilab(input);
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
          BigInt.from(5548),
          PbtOptions(numTests: 400, seed: BigInt.from(5548)),
          (rng) => hostileScilab(0, 60).sample(rng),
          (input) {
            final soft = tryParseScilab(input);
            try {
              final hard = parseScilab(input);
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
