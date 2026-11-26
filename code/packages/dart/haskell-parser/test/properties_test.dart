/// Property tests for `coding_adventures_haskell_parser`, using
/// the in-lane `pbt` package: the closed failure vocabulary, the
/// `file` root shape, and determinism — all with fixed seeds.
library;

import 'package:coding_adventures_haskell_parser/haskell_parser.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

/// Haskell-dense hostile text: declarations, layout, operators, and
/// out-of-alphabet noise.
Gen<String> hostileHaskell(int minLen, int maxLen) {
  final pieces = [
    'module',
    'where',
    'import',
    'let',
    'in',
    'case',
    'of',
    'do',
    'if',
    'then',
    'else',
    'data',
    '=',
    '->',
    '::',
    '|',
    '(',
    ')',
    '[',
    ']',
    ',',
    '"',
    '--',
    'x',
    'foo',
    '0',
    '42',
    '_',
    '@',
    '§',
    ' ',
    '\n',
  ];
  return Gen.list(
      minLen,
      maxLen,
      Gen.integer(BigInt.zero, BigInt.from(pieces.length - 1))
          .map((i) => pieces[i.toInt()])).map((xs) => xs.join(' '));
}

Gen<String> anyVersion() => Gen.integer(
        BigInt.zero, BigInt.from(supportedHaskellParserVersions.length - 1))
    .map((i) => supportedHaskellParserVersions[i.toInt()]);

void main() {
  group('properties', () {
    test('parse fails closed with a known vocabulary', () {
      check(
        'closed-vocabulary',
        checkProperty<(String, String)>(
          BigInt.from(9601),
          PbtOptions(numTests: 200, seed: BigInt.from(9601)),
          (rng) => (
            hostileHaskell(0, 25).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            try {
              parseHaskell(input.$1, input.$2);
            } on LexerError {
              return true;
            } on ArgumentError {
              return true;
            } on GrammarParseError {
              return true;
            }
            return true;
          },
        ),
      );
    });

    test('successful parses root at file', () {
      check(
        'root-shape',
        checkProperty<(String, String)>(
          BigInt.from(9602),
          PbtOptions(numTests: 200, seed: BigInt.from(9602)),
          (rng) => (
            hostileHaskell(0, 25).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            ASTNode tree;
            try {
              tree = parseHaskell(input.$1, input.$2);
            } on LexerError {
              return true;
            } on ArgumentError {
              return true;
            } on GrammarParseError {
              return true;
            }
            return tree.ruleName == 'file';
          },
        ),
      );
    });

    test('parse is deterministic', () {
      check(
        'determinism',
        checkProperty<(String, String)>(
          BigInt.from(9603),
          PbtOptions(numTests: 200, seed: BigInt.from(9603)),
          (rng) => (
            hostileHaskell(0, 25).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            ASTNode? first;
            try {
              first = parseHaskell(input.$1, input.$2);
            } on LexerError {
              return true;
            } on ArgumentError {
              return true;
            } on GrammarParseError {
              return true;
            }
            return parseHaskell(input.$1, input.$2) == first;
          },
        ),
      );
    });
  });
}
