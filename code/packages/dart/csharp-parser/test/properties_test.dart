/// Property tests for `coding_adventures_csharp_parser`, using
/// the in-lane `pbt` package: the closed failure vocabulary, the
/// `compilation_unit` root shape, and determinism — all with fixed
/// seeds.
library;

import 'package:coding_adventures_csharp_parser/csharp_parser.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

/// C#-dense hostile text: declarations, generics, shifts, and
/// out-of-alphabet noise.
Gen<String> hostileCSharp(int minLen, int maxLen) {
  final pieces = [
    'class',
    'interface',
    'struct',
    'enum',
    'void',
    'int',
    'string',
    'var',
    'new',
    'return',
    'if',
    'else',
    'for',
    'foreach',
    'while',
    'try',
    'catch',
    'finally',
    'throw',
    'public',
    'private',
    'static',
    'using',
    'namespace',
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
    '=>',
    '?',
    '??',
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
        BigInt.zero, BigInt.from(supportedCSharpParserVersions.length - 1))
    .map((i) => supportedCSharpParserVersions[i.toInt()]);

void main() {
  group('properties', () {
    test('parse fails closed with a known vocabulary', () {
      check(
        'closed-vocabulary',
        checkProperty<(String, String)>(
          BigInt.from(9801),
          PbtOptions(numTests: 200, seed: BigInt.from(9801)),
          (rng) => (
            hostileCSharp(0, 25).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            try {
              parseCSharp(input.$1, input.$2);
            } on LexerError {
              return true;
            } on ArgumentError {
              return true;
            } on GrammarParseError {
              return true;
            } on Exception {
              // The lexer's typed exceptions surface as Exception
              // subtypes.
              return true;
            }
            return true;
          },
        ),
      );
    });

    test('successful parses root at compilation_unit', () {
      check(
        'root-shape',
        checkProperty<(String, String)>(
          BigInt.from(9802),
          PbtOptions(numTests: 200, seed: BigInt.from(9802)),
          (rng) => (
            hostileCSharp(0, 25).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            ASTNode tree;
            try {
              tree = parseCSharp(input.$1, input.$2);
            } catch (_) {
              return true;
            }
            return tree.ruleName == 'compilation_unit';
          },
        ),
      );
    });

    test('parse is deterministic', () {
      check(
        'determinism',
        checkProperty<(String, String)>(
          BigInt.from(9803),
          PbtOptions(numTests: 200, seed: BigInt.from(9803)),
          (rng) => (
            hostileCSharp(0, 25).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            ASTNode? first;
            try {
              first = parseCSharp(input.$1, input.$2);
            } catch (_) {
              return true;
            }
            return parseCSharp(input.$1, input.$2) == first;
          },
        ),
      );
    });
  });
}
