/// Property tests for `coding_adventures_jsdoc_parser`, using the
/// in-lane `pbt` package: the failure vocabulary over hostile text,
/// the root shape, determinism, the graceful-degradation boundary,
/// positions, valid-document parsing, error shapes, and API
/// agreement — all with fixed seeds.
library;

import 'package:coding_adventures_jsdoc_parser/jsdoc_parser.dart';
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

/// JSDoc-dense hostile text: every tag and type sigil plus
/// whitespace and out-of-alphabet noise.
Gen<String> hostileJsdoc(int minLen, int maxLen) {
  const pieces = [
    '@type',
    '@param',
    '@returns',
    '@throws',
    '@unknown',
    '{',
    '}',
    '(',
    ')',
    '[',
    ']',
    '?',
    '!',
    '|',
    '=',
    ',',
    '.',
    ':',
    ';',
    '*',
    'Foo',
    'number',
    'string',
    'name',
    '_',
    '0',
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

bool hasRule(ASTNode node, String target) {
  if (node.ruleName == target) return true;
  return node.children.any((c) => c is ASTNode && hasRule(c, target));
}

String nestedParenTypeSource(int n) => '@type {${'(' * n}Foo${')' * n}}\n';

void main() {
  group('properties', () {
    test('parse fails closed with engine errors only', () {
      check(
        'closed-vocabulary',
        checkProperty<String>(
          BigInt.from(5511),
          PbtOptions(numTests: 400, seed: BigInt.from(5511)),
          (rng) => hostileJsdoc(0, 60).sample(rng),
          (input) {
            try {
              parseJsdoc(input);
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

    test('successful parses root at document', () {
      check(
        'root-shape',
        checkProperty<String>(
          BigInt.from(5512),
          PbtOptions(numTests: 400, seed: BigInt.from(5512)),
          (rng) => hostileJsdoc(0, 60).sample(rng),
          (input) {
            final ast = tryParseJsdoc(input);
            if (ast == null) return true;
            return ast.ruleName == 'document';
          },
        ),
      );
    });

    test('parse is deterministic', () {
      check(
        'determinism',
        checkProperty<String>(
          BigInt.from(5513),
          PbtOptions(numTests: 200, seed: BigInt.from(5513)),
          (rng) => hostileJsdoc(0, 60).sample(rng),
          (input) {
            final a = tryParseJsdoc(input);
            final b = tryParseJsdoc(input);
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
          BigInt.from(5514),
          PbtOptions(numTests: 400, seed: BigInt.from(5514)),
          (rng) => hostileJsdoc(0, 60).sample(rng),
          (input) {
            final ast = tryParseJsdoc(input);
            if (ast == null) return true;
            for (final t in treeTokens(ast)) {
              if (t.line < 1 || t.column < 1) return false;
            }
            return true;
          },
        ),
      );
    });

    test('degradation boundary is exactly forty-eight levels', () {
      check(
        'degradation-boundary',
        checkProperty<int>(
          BigInt.from(5515),
          PbtOptions(numTests: 60, seed: BigInt.from(5515)),
          (rng) => smallInt(0, 80).sample(rng),
          (depth) {
            // Measured identical on this engine via scratch probe:
            // ≤48 keeps a genuine parenthesized_type node, ≥49
            // degrades to unknown_tag — and the parse succeeds
            // either way (graceful degradation, not rejection).
            final ast = tryParseJsdoc(nestedParenTypeSource(depth));
            if (ast == null) return false;
            final genuine = hasRule(ast, 'parenthesized_type');
            final degraded = hasRule(ast, 'unknown_tag');
            if (depth <= 48) {
              return genuine && !degraded;
            }
            return !genuine && degraded;
          },
        ),
      );
    });

    test('valid documents always parse', () {
      check(
        'valid-corpus',
        checkProperty<int>(
          BigInt.from(5516),
          PbtOptions(numTests: 100, seed: BigInt.from(5516)),
          (rng) => smallInt(0, 9).sample(rng),
          (index) {
            const programs = [
              '',
              '@type {number}\n',
              '@param {string} name\n',
              '@returns {boolean}\n',
              '@type {?Foo}\n',
              '@type {string[]}\n',
              '@type {Foo.Bar.Baz}\n',
              '@throws {Error} when bad\n',
              '@param {string} name\n@returns {boolean}\n',
              '@type {(((Foo)))}\n',
            ];
            return tryParseJsdoc(programs[index]) != null;
          },
        ),
      );
    });

    test('failures carry positioned, non-empty errors', () {
      check(
        'error-shape',
        checkProperty<String>(
          BigInt.from(5517),
          PbtOptions(numTests: 400, seed: BigInt.from(5517)),
          (rng) => hostileJsdoc(0, 60).sample(rng),
          (input) {
            try {
              parseJsdoc(input);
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
          BigInt.from(5518),
          PbtOptions(numTests: 400, seed: BigInt.from(5518)),
          (rng) => hostileJsdoc(0, 60).sample(rng),
          (input) {
            final soft = tryParseJsdoc(input);
            try {
              final hard = parseJsdoc(input);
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
