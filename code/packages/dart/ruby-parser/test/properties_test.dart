/// Property tests for `coding_adventures_ruby_parser`, using the
/// in-lane `pbt` package: failure vocabularies, program roots,
/// determinism, budgets, and release resolution — all with fixed
/// seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<int> smallInt(int lo, int hi) =>
    Gen.integer(BigInt.from(lo), BigInt.from(hi)).map((i) => i.toInt());

/// Ruby-dense hostile text: keywords and operators plus whitespace,
/// strings, and out-of-alphabet noise.
Gen<String> hostileRuby(int minLen, int maxLen) {
  const pieces = [
    'def',
    'end',
    'if',
    'else',
    'while',
    'do',
    'return',
    'super',
    'yield',
    'puts',
    'x',
    'foo',
    '_1',
    '1',
    '1.5',
    '"',
    "'",
    '#{',
    '}',
    '#',
    '/',
    '%w[',
    ']',
    '<<EOF',
    '(',
    ')',
    '{',
    '}',
    '[',
    ']',
    '=',
    '==',
    '=>',
    '+',
    '-',
    '*',
    '&.',
    '->',
    '..',
    ':',
    '::',
    ';',
    ',',
    '.',
    '@',
    '?',
    '!',
    '|',
    '\n',
    '\r',
    ' ',
    '\t',
    '\\',
    'é',
  ];
  return Gen.list(minLen, maxLen, smallInt(0, pieces.length - 1))
      .map((idx) => idx.map((i) => pieces[i]).join());
}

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

void main() {
  group('properties', () {
    test('parse ruby throws state error only', () {
      check(
        'legacy-vocabulary',
        checkProperty<String>(
          BigInt.from(6301),
          PbtOptions(numTests: 300, seed: BigInt.from(6301)),
          (rng) => hostileRuby(0, 60).sample(rng),
          (input) {
            try {
              parseRuby(input);
            } on StateError {
              // Expected failure vocabulary.
            }
            return true;
          },
        ),
      );
    });

    test('release frontend throws frontend errors only', () {
      check(
        'release-vocabulary',
        checkProperty<String>(
          BigInt.from(6302),
          PbtOptions(numTests: 200, seed: BigInt.from(6302)),
          (rng) => hostileRuby(0, 60).sample(rng),
          (input) {
            for (final release in supportedParserReleases()) {
              try {
                parseRubyAt(input, release, const FrontendBudgets());
              } on RubyFrontendError {
                // Expected failure vocabulary.
              }
              try {
                tokenizeRubyAt(input, release, const FrontendBudgets());
              } on RubyFrontendError {
                // Expected failure vocabulary.
              }
            }
            return true;
          },
        ),
      );
    });

    test('successful parses root at program', () {
      check(
        'program-root',
        checkProperty<String>(
          BigInt.from(6303),
          PbtOptions(numTests: 300, seed: BigInt.from(6303)),
          (rng) => hostileRuby(0, 60).sample(rng),
          (input) {
            try {
              if (parseRuby(input).ruleName != 'program') return false;
            } on StateError {
              // Failed parses have no root to check.
            }
            for (final release in ['0.49', '3.3.6']) {
              try {
                final parsed =
                    parseRubyAt(input, release, const FrontendBudgets());
                if (parsed.ast.ruleName != 'program') return false;
                if (parsed.release != release) return false;
              } on RubyFrontendError {
                // Failed parses have no root to check.
              }
            }
            return true;
          },
        ),
      );
    });

    test('parsing is deterministic', () {
      check(
        'determinism',
        checkProperty<String>(
          BigInt.from(6304),
          PbtOptions(numTests: 150, seed: BigInt.from(6304)),
          (rng) => hostileRuby(0, 80).sample(rng),
          (input) {
            String? legacy;
            try {
              legacy = sketch(parseRuby(input));
            } on StateError {
              legacy = null;
            }
            String? legacy2;
            try {
              legacy2 = sketch(parseRuby(input));
            } on StateError {
              legacy2 = null;
            }
            if (legacy != legacy2) return false;
            for (final release in ['0.49', '3.3.6']) {
              String? a;
              try {
                a = sketch(
                    parseRubyAt(input, release, const FrontendBudgets()).ast);
              } on RubyFrontendError {
                a = null;
              }
              String? b;
              try {
                b = sketch(
                    parseRubyAt(input, release, const FrontendBudgets()).ast);
              } on RubyFrontendError {
                b = null;
              }
              if (a != b) return false;
            }
            return true;
          },
        ),
      );
    });

    test('zero source budget always refuses', () {
      check(
        'zero-budget',
        checkProperty<String>(
          BigInt.from(6305),
          PbtOptions(numTests: 100, seed: BigInt.from(6305)),
          (rng) => hostileRuby(1, 40).sample(rng),
          (input) {
            for (final release in supportedParserReleases()) {
              try {
                parseRubyAt(
                    input, release, const FrontendBudgets(maxSourceBytes: 0));
              } on RubyBudgetExceeded catch (e) {
                if (e.which != 'source bytes') return false;
                continue;
              }
              return false;
            }
            return true;
          },
        ),
      );
    });

    test('release resolution is total and deterministic', () {
      check(
        'resolve-determinism',
        checkProperty<String>(
          BigInt.from(6306),
          PbtOptions(numTests: 200, seed: BigInt.from(6306)),
          (rng) => hostileRuby(0, 20).sample(rng),
          (input) {
            String? a;
            try {
              a = resolveRubyRelease(input);
            } on RubyFrontendError catch (e) {
              a = e.toString();
            }
            String? b;
            try {
              b = resolveRubyRelease(input);
            } on RubyFrontendError catch (e) {
              b = e.toString();
            }
            return a == b;
          },
        ),
      );
    });

    test('every release resolves to itself', () {
      check(
        'release-identity',
        checkProperty<int>(
          BigInt.from(6307),
          PbtOptions(numTests: 25, seed: BigInt.from(6307)),
          (rng) =>
              smallInt(0, supportedParserReleases().length - 1).sample(rng),
          (i) {
            final release = supportedParserReleases()[i];
            return resolveRubyRelease(release) == release &&
                releaseGrammarClasses(release) != null &&
                releaseParserGrammar(release) != null;
          },
        ),
      );
    });
  });
}
