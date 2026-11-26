/// Property tests for `coding_adventures_javascript_parser`, using
/// the in-lane `pbt` package: the closed failure vocabulary of the
/// typed-program pipeline, bridge fail-closed behavior on hostile
/// inputs that parse, determinism, and JSON round-trips — all with
/// fixed seeds.
library;

import 'dart:convert';

import 'package:coding_adventures_javascript_ast/javascript_ast.dart' as jsast;
import 'package:coding_adventures_javascript_parser/javascript_parser.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

final String _ls = String.fromCharCode(0x2028);
final String _ps = String.fromCharCode(0x2029);

/// JS-dense hostile text: every sigil and keyword plus whitespace,
/// templates, comments, and out-of-alphabet noise.
Gen<String> hostileJs(int minLen, int maxLen) {
  final pieces = [
    '(',
    ')',
    '[',
    ']',
    '{',
    '}',
    '/',
    '/=',
    '//',
    '/*',
    '*/',
    '`',
    r'${',
    "'",
    '"',
    ';',
    ',',
    '.',
    ':',
    '?',
    '=>',
    '...',
    '===',
    '!==',
    '==',
    '!=',
    '<!--',
    '-->',
    '--',
    '++',
    'let',
    'const',
    'var',
    'function',
    'return',
    'if',
    'else',
    'class',
    'extends',
    'new',
    'this',
    'super',
    'import',
    'export',
    'from',
    'as',
    'async',
    'await',
    'yield',
    '?.',
    '??',
    '0',
    '42',
    '10n',
    '0x1F',
    '#!',
    '@',
    '#x',
    '§',
    ' ',
    '\n',
    '\r',
    _ls,
    _ps,
    'x',
    'foo',
  ];
  return Gen.list(
      minLen,
      maxLen,
      Gen.integer(BigInt.zero, BigInt.from(pieces.length - 1))
          .map((i) => pieces[i.toInt()])).map((xs) => xs.join(' '));
}

Gen<EsVersion> anyVersion() =>
    Gen.integer(BigInt.zero, BigInt.from(EsVersion.values.length - 1))
        .map((i) => EsVersion.values[i.toInt()]);

void main() {
  group('properties', () {
    test('typed program fails closed with a known vocabulary', () {
      check(
        'closed-vocabulary',
        checkProperty<(String, EsVersion)>(
          BigInt.from(9201),
          PbtOptions(numTests: 200, seed: BigInt.from(9201)),
          (rng) => (
            hostileJs(0, 40).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            try {
              parseJavascriptProgram(input.$1, input.$2);
            } on LexerError {
              return true;
            } on String catch (e) {
              return e.startsWith('JavaScript parse failed');
            } on BridgeError {
              return true;
            }
            return true;
          },
        ),
      );
    });

    test('bridge fails closed on hostile inputs that parse', () {
      // The key bridge property: whenever the CST parses, lowering it
      // either succeeds or throws BridgeError — never a raw Dart error
      // (RangeError, StateError, TypeError, ...) from a shape mismatch.
      check(
        'bridge-fail-closed',
        checkProperty<(String, EsVersion)>(
          BigInt.from(9202),
          PbtOptions(numTests: 200, seed: BigInt.from(9202)),
          (rng) => (
            hostileJs(0, 40).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            ASTNode node;
            try {
              node = parseJavascriptTyped(input.$1, input.$2);
            } on LexerError {
              return true;
            } on String catch (e) {
              return e.startsWith('JavaScript parse failed');
            }
            try {
              grammarToProgram(node, input.$2);
            } on BridgeError {
              return true;
            }
            return true;
          },
        ),
      );
    });

    test('successful parses are deterministic', () {
      check(
        'determinism',
        checkProperty<(String, EsVersion)>(
          BigInt.from(9203),
          PbtOptions(numTests: 200, seed: BigInt.from(9203)),
          (rng) => (
            hostileJs(0, 40).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            String? first;
            try {
              first = parseJavascriptProgram(input.$1, input.$2).toJsonString();
            } on LexerError {
              return true;
            } on String catch (e) {
              return e.startsWith('JavaScript parse failed');
            } on BridgeError {
              return true;
            }
            final second =
                parseJavascriptProgram(input.$1, input.$2).toJsonString();
            return first == second;
          },
        ),
      );
    });

    test('deserialized programs are a fixed point', () {
      // NOTE: exact `fromJson(toJson(p)) == p` is NOT a reference property:
      // serde's untagged `ProgramItem` tries `Statement` first, so a
      // top-level declaration normalizes to Statement-wrapped form on the
      // first trip (and the Dart `fromJson` routes the other way). What
      // must hold is that one trip reaches a fixed point: a second trip
      // changes nothing.
      check(
        'json-fixed-point',
        checkProperty<(String, EsVersion)>(
          BigInt.from(9204),
          PbtOptions(numTests: 200, seed: BigInt.from(9204)),
          (rng) => (
            hostileJs(0, 40).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            jsast.Program program;
            try {
              program = parseJavascriptProgram(input.$1, input.$2);
            } on LexerError {
              return true;
            } on String catch (e) {
              return e.startsWith('JavaScript parse failed');
            } on BridgeError {
              return true;
            }
            final once = jsast.Program.fromJson(
              jsonDecode(program.toJsonString()) as Map<String, Object?>,
            );
            final twice = jsast.Program.fromJson(
              jsonDecode(once.toJsonString()) as Map<String, Object?>,
            );
            return twice == once;
          },
        ),
      );
    });

    test('whitespace-only inputs bridge to empty programs', () {
      check(
        'whitespace-empty',
        checkProperty<String>(
          BigInt.from(9205),
          PbtOptions(numTests: 100, seed: BigInt.from(9205)),
          (rng) => Gen.list(
                  0,
                  12,
                  Gen.integer(BigInt.zero, BigInt.from(5))
                      .map((i) => [' ', '\t', '\n', '\r', _ls, _ps][i.toInt()]))
              .sample(rng)
              .join(),
          (input) {
            final program = parseJavascriptProgram(input, EsVersion.es2025);
            return program.body.isEmpty;
          },
        ),
      );
    });
  });
}
