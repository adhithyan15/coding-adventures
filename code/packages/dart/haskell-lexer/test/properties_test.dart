/// Property tests for `coding_adventures_haskell_lexer`, using
/// the in-lane `pbt` package: the closed failure vocabulary, EOF
/// shape, sane positions, and determinism — all with fixed seeds.
library;

import 'package:coding_adventures_haskell_lexer/haskell_lexer.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

/// Haskell-dense hostile text: keywords, layout, operators, strings,
/// comments, and out-of-alphabet noise.
Gen<String> hostileHaskell(int minLen, int maxLen) {
  final pieces = [
    'let',
    'in',
    'where',
    'case',
    'of',
    'do',
    'if',
    'then',
    'else',
    'data',
    'type',
    'class',
    'instance',
    'module',
    'import',
    '=',
    '->',
    '=>',
    '<-',
    '::',
    '|',
    '\\',
    '(',
    ')',
    '[',
    ']',
    '{',
    '}',
    ',',
    ';',
    '"',
    "'",
    '--',
    '{-',
    '-}',
    'x',
    'foo',
    '0',
    '42',
    '_',
    '@',
    '§',
    ' ',
    '\n',
    '\r',
    '\t',
  ];
  return Gen.list(
      minLen,
      maxLen,
      Gen.integer(BigInt.zero, BigInt.from(pieces.length - 1))
          .map((i) => pieces[i.toInt()])).map((xs) => xs.join(' '));
}

Gen<String> anyVersion() =>
    Gen.integer(BigInt.zero, BigInt.from(supportedHaskellVersions.length - 1))
        .map((i) => supportedHaskellVersions[i.toInt()]);

bool sanePositions(List<Token> tokens) {
  var line = 1;
  var column = 1;
  for (final t in tokens) {
    if (t.line < 1 || t.column < 1) return false;
    if (t.line < line || (t.line == line && t.column < column)) {
      return false;
    }
    line = t.line;
    column = t.column;
  }
  return true;
}

void main() {
  group('properties', () {
    test('tokenize fails closed with LexerError only', () {
      check(
        'closed-vocabulary',
        checkProperty<(String, String)>(
          BigInt.from(9501),
          PbtOptions(numTests: 300, seed: BigInt.from(9501)),
          (rng) => (
            hostileHaskell(0, 30).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            try {
              tokenizeHaskell(input.$1, input.$2);
            } on LexerError {
              return true;
            }
            return true;
          },
        ),
      );
    });

    test('successful runs end in exactly one EOF', () {
      check(
        'eof-shape',
        checkProperty<(String, String)>(
          BigInt.from(9502),
          PbtOptions(numTests: 300, seed: BigInt.from(9502)),
          (rng) => (
            hostileHaskell(0, 30).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            late final List<Token> tokens;
            try {
              tokens = tokenizeHaskell(input.$1, input.$2);
            } on LexerError {
              return true;
            }
            return tokens.isNotEmpty &&
                tokens.last.type == 'EOF' &&
                tokens.where((t) => t.type == 'EOF').length == 1;
          },
        ),
      );
    });

    test('positions are sane and monotonic', () {
      check(
        'positions',
        checkProperty<(String, String)>(
          BigInt.from(9503),
          PbtOptions(numTests: 300, seed: BigInt.from(9503)),
          (rng) => (
            hostileHaskell(0, 30).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            late final List<Token> tokens;
            try {
              tokens = tokenizeHaskell(input.$1, input.$2);
            } on LexerError {
              return true;
            }
            return sanePositions(tokens);
          },
        ),
      );
    });

    test('tokenize is deterministic', () {
      check(
        'determinism',
        checkProperty<(String, String)>(
          BigInt.from(9504),
          PbtOptions(numTests: 300, seed: BigInt.from(9504)),
          (rng) => (
            hostileHaskell(0, 30).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            late final List<Token> first;
            try {
              first = tokenizeHaskell(input.$1, input.$2);
            } on LexerError {
              return true;
            }
            final second = tokenizeHaskell(input.$1, input.$2);
            if (first.length != second.length) return false;
            for (var i = 0; i < first.length; i++) {
              if (first[i] != second[i]) return false;
            }
            return true;
          },
        ),
      );
    });
  });
}
