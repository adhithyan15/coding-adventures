/// Property tests for `coding_adventures_javascript_lexer`, using
/// the in-lane `pbt` package: the closed failure vocabulary, EOF
/// shape, determinism, sane monotonic positions, comment
/// suppression, and CV plumbing — all with fixed seeds.
library;

import 'package:coding_adventures_correlation_vector/correlation_vector.dart';
import 'package:coding_adventures_javascript_lexer/javascript_lexer.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_lexer/lexer.dart';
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
    '0',
    '42',
    '10n',
    '#!',
    '@',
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
        checkProperty<(String, EsVersion)>(
          BigInt.from(9101),
          PbtOptions(numTests: 400, seed: BigInt.from(9101)),
          (rng) => (
            hostileJs(0, 40).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            try {
              tokenizeJavascriptTyped(input.$1, input.$2);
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
        checkProperty<(String, EsVersion)>(
          BigInt.from(9102),
          PbtOptions(numTests: 400, seed: BigInt.from(9102)),
          (rng) => (
            hostileJs(0, 40).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            List<Token> tokens;
            try {
              tokens = tokenizeJavascriptTyped(input.$1, input.$2);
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

    test('tokenize is deterministic', () {
      check(
        'determinism',
        checkProperty<(String, EsVersion)>(
          BigInt.from(9103),
          PbtOptions(numTests: 400, seed: BigInt.from(9103)),
          (rng) => (
            hostileJs(0, 40).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            List<Token>? a;
            List<Token>? b;
            try {
              a = tokenizeJavascriptTyped(input.$1, input.$2);
            } on LexerError {
              a = null;
            }
            try {
              b = tokenizeJavascriptTyped(input.$1, input.$2);
            } on LexerError {
              b = null;
            }
            if (a == null || b == null) return a == null && b == null;
            if (a.length != b.length) return false;
            for (var i = 0; i < a.length; i++) {
              if (a[i] != b[i]) return false;
            }
            return true;
          },
        ),
      );
    });

    test('positions are sane and monotonic', () {
      check(
        'positions',
        checkProperty<(String, EsVersion)>(
          BigInt.from(9104),
          PbtOptions(numTests: 400, seed: BigInt.from(9104)),
          (rng) => (
            hostileJs(0, 40).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            List<Token> tokens;
            try {
              tokens = tokenizeJavascriptTyped(input.$1, input.$2);
            } on LexerError {
              return true;
            }
            return sanePositions(tokens);
          },
        ),
      );
    });

    test('comments never surface as tokens', () {
      check(
        'comments-suppressed',
        checkProperty<(String, EsVersion)>(
          BigInt.from(9105),
          PbtOptions(numTests: 400, seed: BigInt.from(9105)),
          (rng) => (
            hostileJs(0, 40).sample(rng),
            anyVersion().sample(rng),
          ),
          (input) {
            List<Token> tokens;
            try {
              tokens = tokenizeJavascriptTyped(input.$1, input.$2);
            } on LexerError {
              return true;
            }
            return tokens.every((t) =>
                t.type != 'LINE_COMMENT' &&
                t.type != 'BLOCK_COMMENT' &&
                t.type != 'HTML_CLOSE_COMMENT_REST');
          },
        ),
      );
    });

    test('cv plumbing assigns unique resolvable ids', () {
      check(
        'cv-plumbing',
        checkProperty<String>(
          BigInt.from(9106),
          PbtOptions(numTests: 200, seed: BigInt.from(9106)),
          (rng) => hostileJs(0, 40).sample(rng),
          (input) {
            final cv = CVLog(enabled: true);
            List<TokenWithCv> tokens;
            try {
              tokens = tokenizeJavascriptWithCv(
                  input, 'prop.js', EsVersion.es2025, cv);
            } on LexerError {
              return true;
            }
            final plain = tokenizeJavascriptTyped(input, EsVersion.es2025);
            if (plain.length != tokens.length) return false;
            final ids = [for (final t in tokens) t.cv];
            if (ids.any((id) => id.isEmpty)) return false;
            if (ids.toSet().length != ids.length) return false;
            for (var i = 0; i < tokens.length; i++) {
              final t = tokens[i];
              if (t.token != plain[i]) return false;
              final entry = cv.get(t.cv);
              if (entry == null) return false;
              final origin = entry.origin;
              if (origin == null) return false;
              if (origin.source != 'prop.js') return false;
              if (!origin.location.contains(':')) return false;
            }
            return true;
          },
        ),
      );
    });
  });
}
