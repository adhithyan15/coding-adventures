/// Property tests for `coding_adventures_dot_lexer`, using the
/// in-lane `pbt` package: totality (never throws), the EOF sentinel
/// shape, error recovery, and determinism — all with fixed seeds.
library;

import 'package:coding_adventures_dot_lexer/dot_lexer.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

/// DOT-dense hostile text: keywords, punctuation, edge operators,
/// strings, comments, and out-of-alphabet noise.
Gen<String> hostileDot(int minLen, int maxLen) {
  final pieces = [
    'digraph',
    'graph',
    'strict',
    'node',
    'edge',
    'subgraph',
    '{',
    '}',
    '[',
    ']',
    '=',
    ';',
    ',',
    ':',
    '->',
    '--',
    '"',
    r'\"',
    '<',
    '>',
    '//',
    '/*',
    '*/',
    'foo',
    '_bar',
    '3.14',
    '-42',
    '.5',
    '@',
    r'$',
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

void main() {
  group('properties', () {
    test('tokenise never throws and always ends with eof', () {
      check(
        'total-eof',
        checkProperty<String>(
          BigInt.from(9401),
          PbtOptions(numTests: 400, seed: BigInt.from(9401)),
          (rng) => hostileDot(0, 30).sample(rng),
          (input) {
            final r = tokenise(input);
            return r.tokens.isNotEmpty &&
                r.tokens.last.kind == DotTokenKind.eof;
          },
        ),
      );
    });

    test('error positions are sane', () {
      check(
        'error-positions',
        checkProperty<String>(
          BigInt.from(9402),
          PbtOptions(numTests: 400, seed: BigInt.from(9402)),
          (rng) => hostileDot(0, 30).sample(rng),
          (input) {
            final r = tokenise(input);
            for (final e in r.errors) {
              if (e.line < 1 || e.col < 1 || e.message.isEmpty) {
                return false;
              }
            }
            for (final t in r.tokens) {
              if (t.line < 1 || t.col < 1) return false;
            }
            return true;
          },
        ),
      );
    });

    test('tokenise is deterministic', () {
      check(
        'determinism',
        checkProperty<String>(
          BigInt.from(9403),
          PbtOptions(numTests: 400, seed: BigInt.from(9403)),
          (rng) => hostileDot(0, 30).sample(rng),
          (input) {
            final a = tokenise(input);
            final b = tokenise(input);
            if (a.tokens.length != b.tokens.length) return false;
            for (var i = 0; i < a.tokens.length; i++) {
              if (a.tokens[i] != b.tokens[i]) return false;
            }
            if (a.errors.length != b.errors.length) return false;
            for (var i = 0; i < a.errors.length; i++) {
              if (a.errors[i] != b.errors[i]) return false;
            }
            return true;
          },
        ),
      );
    });

    test('non-identifier tokens carry no value', () {
      // Ids may be empty (`""` and `<>` are empty identifiers, as in the
      // reference); every other kind must have an empty value.
      check(
        'value-shape',
        checkProperty<String>(
          BigInt.from(9404),
          PbtOptions(numTests: 400, seed: BigInt.from(9404)),
          (rng) => hostileDot(0, 30).sample(rng),
          (input) {
            final r = tokenise(input);
            for (final t in r.tokens) {
              if (t.kind != DotTokenKind.id && t.value.isNotEmpty) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
