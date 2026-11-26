/// Property tests for `coding_adventures_dartmouth_basic_parser`,
/// using the in-lane `pbt` package: the failure vocabulary over
/// hostile text, the root shape, determinism, all three
/// recursion-shape depth boundaries, positions, valid-program
/// parsing, error shapes, and API agreement — all with fixed seeds.
library;

import 'package:coding_adventures_dartmouth_basic_parser/dartmouth_basic_parser.dart';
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

/// BASIC-dense hostile text: every statement keyword and sigil plus
/// whitespace and out-of-alphabet noise.
Gen<String> hostileBasic(int minLen, int maxLen) {
  const pieces = [
    '10',
    'LET',
    'PRINT',
    'INPUT',
    'IF',
    'THEN',
    'GOTO',
    'GOSUB',
    'RETURN',
    'FOR',
    'TO',
    'STEP',
    'NEXT',
    'END',
    'STOP',
    'REM',
    'READ',
    'DATA',
    'RESTORE',
    'DIM',
    'DEF',
    'X',
    'A',
    'FNA',
    'SIN',
    '=',
    '<',
    '>',
    '<=',
    '>=',
    '<>',
    '+',
    '-',
    '*',
    '/',
    '^',
    '(',
    ')',
    ',',
    ';',
    '"',
    '\n',
    '\r',
    ' ',
    '\t',
    '0',
    '5',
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

String nestedParenSource(int n) => '10 LET X = ${'(' * n}1${')' * n}\n';
String nestedPowerSource(int n) => '10 LET X = ${'2^' * n}2\n';
String nestedIndexSource(int n) => '10 LET X = ${'A(' * n}1${')' * n}\n';

void main() {
  group('properties', () {
    test('parse fails closed with engine errors only', () {
      check(
        'closed-vocabulary',
        checkProperty<String>(
          BigInt.from(5551),
          PbtOptions(numTests: 400, seed: BigInt.from(5551)),
          (rng) => hostileBasic(0, 60).sample(rng),
          (input) {
            try {
              parseDartmouthBasic(input);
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
          BigInt.from(5552),
          PbtOptions(numTests: 400, seed: BigInt.from(5552)),
          (rng) => hostileBasic(0, 60).sample(rng),
          (input) {
            final ast = tryParseDartmouthBasic(input);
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
          BigInt.from(5553),
          PbtOptions(numTests: 200, seed: BigInt.from(5553)),
          (rng) => hostileBasic(0, 60).sample(rng),
          (input) {
            final a = tryParseDartmouthBasic(input);
            final b = tryParseDartmouthBasic(input);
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
          BigInt.from(5554),
          PbtOptions(numTests: 400, seed: BigInt.from(5554)),
          (rng) => hostileBasic(0, 60).sample(rng),
          (input) {
            final ast = tryParseDartmouthBasic(input);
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
          BigInt.from(5555),
          PbtOptions(numTests: 60, seed: BigInt.from(5555)),
          (rng) => smallInt(0, 2).sample(rng),
          (shape) {
            // Trip points re-measured on this engine via scratch
            // binary-search probes, all identical to the reference:
            // parens 23, power 112, index 19.
            switch (shape) {
              case 0:
                return tryParseDartmouthBasic(nestedParenSource(22)) != null &&
                    tryParseDartmouthBasic(nestedParenSource(23)) == null;
              case 1:
                return tryParseDartmouthBasic(nestedPowerSource(111)) != null &&
                    tryParseDartmouthBasic(nestedPowerSource(112)) == null;
              default:
                return tryParseDartmouthBasic(nestedIndexSource(18)) != null &&
                    tryParseDartmouthBasic(nestedIndexSource(19)) == null;
            }
          },
        ),
      );
    });

    test('valid programs always parse', () {
      check(
        'valid-corpus',
        checkProperty<int>(
          BigInt.from(5556),
          PbtOptions(numTests: 100, seed: BigInt.from(5556)),
          (rng) => smallInt(0, 9).sample(rng),
          (index) {
            const programs = [
              '10 LET X = 5\n',
              '10 PRINT "HELLO, WORLD"\n20 END\n',
              '10 FOR I = 1 TO 10\n20 PRINT I\n30 NEXT I\n40 END\n',
              '10 IF X = 5 THEN 100\n',
              '10 GOSUB 200\n200 RETURN\n',
              '10 DIM A(100)\n',
              '10 DEF FNA(X) = X * X\n',
              '10 LET X = SIN(3.14159)\n',
              '10 READ X\n20 PRINT X\n30 DATA 42\n40 END\n',
              '10 LET X = 2 + 3 * 4 ^ 2\n',
            ];
            return tryParseDartmouthBasic(programs[index]) != null;
          },
        ),
      );
    });

    test('failures carry positioned, non-empty errors', () {
      check(
        'error-shape',
        checkProperty<String>(
          BigInt.from(5557),
          PbtOptions(numTests: 400, seed: BigInt.from(5557)),
          (rng) => hostileBasic(0, 60).sample(rng),
          (input) {
            try {
              parseDartmouthBasic(input);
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
          BigInt.from(5558),
          PbtOptions(numTests: 400, seed: BigInt.from(5558)),
          (rng) => hostileBasic(0, 60).sample(rng),
          (input) {
            final soft = tryParseDartmouthBasic(input);
            try {
              final hard = parseDartmouthBasic(input);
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
