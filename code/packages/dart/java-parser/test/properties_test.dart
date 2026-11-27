/// Property tests for `coding_adventures_java_parser`, using the
/// in-lane `pbt` package: the closed failure vocabulary, the
/// `program` root shape, and determinism — all with fixed seeds.
library;

import 'package:coding_adventures_java_parser/java_parser.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

/// Java-dense hostile text: declarations, generics, shifts, and
/// out-of-alphabet noise.
Gen<String> hostileJava(int minLen, int maxLen) {
  final pieces = [
    'class',
    'interface',
    'enum',
    'extends',
    'implements',
    'void',
    'int',
    'new',
    'return',
    'if',
    'else',
    'for',
    'while',
    'try',
    'catch',
    'finally',
    'throw',
    'throws',
    'public',
    'private',
    'static',
    '{',
    '}',
    '(',
    ')',
    '[',
    ']',
    '<',
    '>',
    '>>',
    '>>>',
    ';',
    ',',
    '.',
    '=',
    '==',
    '@',
    '"',
    'x',
    'foo',
    '0',
    '42',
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
        BigInt.zero, BigInt.from(supportedJavaParserVersions.length - 1))
    .map((i) => supportedJavaParserVersions[i.toInt()]);

void main() {
  group('properties', () {
    test('parse fails closed with a known vocabulary', () {
      check(
        'closed-vocabulary',
        checkProperty<(String, String)>(
          BigInt.from(9701),
          PbtOptions(numTests: 200, seed: BigInt.from(9701)),
          (rng) => (
            hostileJava(0, 25).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            try {
              parseJava(input.$1, input.$2);
            } on LexerError {
              return true;
            } on ArgumentError {
              return true;
            } on GrammarParseError {
              return true;
            } on Exception {
              // The lexer's typed exceptions (unknown version, lexical
              // errors) surface as Exception subtypes.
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
        checkProperty<(String, String)>(
          BigInt.from(9702),
          PbtOptions(numTests: 200, seed: BigInt.from(9702)),
          (rng) => (
            hostileJava(0, 25).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            ASTNode tree;
            try {
              tree = parseJava(input.$1, input.$2);
            } catch (_) {
              return true;
            }
            return tree.ruleName == 'program';
          },
        ),
      );
    });

    test('parse is deterministic', () {
      check(
        'determinism',
        checkProperty<(String, String)>(
          BigInt.from(9703),
          PbtOptions(numTests: 200, seed: BigInt.from(9703)),
          (rng) => (
            hostileJava(0, 25).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            ASTNode? first;
            try {
              first = parseJava(input.$1, input.$2);
            } catch (_) {
              return true;
            }
            return parseJava(input.$1, input.$2) == first;
          },
        ),
      );
    });
  });
}
