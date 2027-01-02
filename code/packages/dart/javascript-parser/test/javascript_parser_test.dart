import 'dart:math';

import 'package:coding_adventures_javascript_parser/coding_adventures_javascript_parser.dart';
import 'package:test/test.dart';

const List<String> _modernVersions = <String>[
  'es2015',
  'es2016',
  'es2017',
  'es2018',
  'es2019',
  'es2020',
  'es2021',
  'es2022',
  'es2023',
  'es2024',
  'es2025',
];

void main() {
  group('Version Resolution & Public API', () {
    test('Resolves default, canonical editions, and es6 alias', () {
      expect(resolveJavascriptParserVersion(), equals('javascript'));
      expect(resolveJavascriptParserVersion(''), equals('javascript'));
      expect(resolveJavascriptParserVersion('es6'), equals('es2015'));
      for (final version in supportedJavascriptParserVersions) {
        expect(resolveJavascriptParserVersion(version), equals(version));
        expect(
          resolveJavascriptParserVersion(version.toUpperCase()),
          equals(version),
        );
      }
    });

    test('Aliases and parser wrappers produce identical AST root', () {
      const sample = 'let x = 1 + 2;';
      final p1 = createJavascriptParser(sample);
      final p2 = createJavaScriptParser(sample);
      expect(p1.version, equals('javascript'));
      expect(p2.version, equals('javascript'));

      final ast1 = parseJavascript(sample);
      final ast2 = parseJavaScript(sample);
      final ast3 = parseJavascriptTokens(p1.tokens);
      final ast4 = parseJavaScriptTokens(p1.tokens);

      expect(ast1.ruleName, equals('program'));
      expect(ast2.ruleName, equals('program'));
      expect(ast3.ruleName, equals('program'));
      expect(ast4.ruleName, equals('program'));
      expect(() => (p1.tokens as dynamic).add(p1.tokens.first),
          throwsUnsupportedError);
    });

    test('Parses representative statements across all 15 editions', () {
      final genericAst = parseJavascript('let x = 1 + 2;');
      expect(genericAst.ruleName, equals('program'));
      expect(genericAst.children, isNotEmpty);

      for (final v in const <String>['es1', 'es3', 'es5']) {
        final ast = parseJavascript('var x = 1 + 2;', version: v);
        expect(ast.ruleName, equals('program'), reason: 'Failed for $v');
      }

      for (final v in _modernVersions) {
        final ast = parseJavascript(
          'const add = (a, b) => a + b;\n'
          'class Box { constructor(v) { this.v = v; } }\n'
          'export const msg = `hi \${add}`;',
          version: v,
        );
        expect(ast.ruleName, equals('program'), reason: 'Failed for $v');
      }

      expect(
        parseJavascript('const v = a?.b ?? 1;', version: 'es2020').ruleName,
        equals('program'),
      );
      expect(
        parseJavascript('const v = a?.b ?? 1;', version: 'es2025').ruleName,
        equals('program'),
      );
    });

    test('Parses flat comparison-list arguments without tripping depth limit',
        () {
      final args = List<String>.generate(25, (_) => 'a < b').join(', ');
      final ast = parseJavascript('f($args);', version: 'es2025');
      expect(ast.ruleName, equals('program'));
    });
  });

  group('Standing Rule #20 & 5-Class Security Showcase', () {
    test('Class 1 (CWE-400): Rejects token streams exceeding maxTokenCount',
        () {
      final tokens = List<Token>.generate(
        maxTokenCount + 1,
        (i) => Token(type: 'NAME', value: 'x', line: 1, column: i + 1),
      );
      try {
        JavascriptParser.fromTokens(tokens);
        fail('Expected JavascriptParseException.tokenCountExceeded');
      } on JavascriptParseException catch (e) {
        expect(
          e.errorCode,
          equals(JavascriptParserErrorCode.tokenCountExceeded),
        );
        expect(e.errorId, equals(errorIdTokenCountExceeded));
        expect(e.toString(), equals(messageTokenCountExceeded));
      }
    });

    test('Class 2 (CWE-674): Rejects deeply nested delimiters', () {
      final depth = maxNestingDepth + 1;
      for (final (open, close) in const <(String, String)>[
        ('(', ')'),
        ('{', '}'),
        ('[', ']'),
      ]) {
        final src = '${open * depth}1${close * depth};';
        try {
          parseJavascript(src, version: 'es2025');
          fail('Expected nestingTooDeep for $open$close');
        } on JavascriptParseException catch (e) {
          expect(e.errorCode, equals(JavascriptParserErrorCode.nestingTooDeep));
          expect(e.errorId, equals(errorIdNestingTooDeep));
          expect(e.toString(), equals(messageNestingTooDeep));
        }
      }
    });

    test(
        'Class 3 (CWE-674): Counts prefix operator chains and maps GrammarDepthExceededError',
        () {
      final bangs = '${'!' * (maxNestingDepth + 1)}x;';
      expect(
        () => parseJavascript(bangs, version: 'es2025'),
        throwsA(
          isA<JavascriptParseException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JavascriptParserErrorCode.nestingTooDeep),
          ),
        ),
      );

      final yields = '${'yield ' * (maxNestingDepth + 1)}x;';
      expect(
        () => parseJavascript(yields, version: 'es2025'),
        throwsA(
          isA<JavascriptParseException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JavascriptParserErrorCode.nestingTooDeep),
          ),
        ),
      );

      final mixed = '${'(' * 32}${'typeof ' * 33}x${')' * 32};';
      expect(
        () => parseJavascript(mixed, version: 'es2025'),
        throwsA(
          isA<JavascriptParseException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(JavascriptParserErrorCode.nestingTooDeep),
          ),
        ),
      );

      // Directly force GrammarDepthExceededError inside GrammarParser (#22378)
      // and confirm it maps to nestingTooDeep, NOT syntaxError.
      try {
        parseJavascript(
          'let x = (((1)));',
          version: 'es2025',
          options: const GrammarParserOptions(maxDepth: 5),
        );
        fail('Expected nestingTooDeep from GrammarDepthExceededError');
      } on JavascriptParseException catch (e) {
        expect(e.errorCode, equals(JavascriptParserErrorCode.nestingTooDeep));
        expect(e.toString(), equals(messageNestingTooDeep));
      }
    });

    test('Class 4 (CWE-209): Payload-blind syntax and version diagnostics', () {
      const secretVersion = 'es9999_SECRET_VER';
      try {
        resolveJavascriptParserVersion(secretVersion);
        fail('Expected InvalidJavascriptParserVersionException');
      } on InvalidJavascriptParserVersionException catch (e) {
        expect(e.errorCode, equals(JavascriptParserErrorCode.invalidVersion));
        expect(e.errorId, equals(errorIdInvalidVersion));
        expect(e.toString(), equals(messageInvalidVersion));
        expect(e.toString(), isNot(contains(secretVersion)));
      }

      const secretSource = 'let SUPER_SECRET_IDENT = ;';
      try {
        parseJavascript(secretSource, version: 'es2025');
        fail('Expected JavascriptParseException.syntaxError');
      } on JavascriptParseException catch (e) {
        expect(e.errorCode, equals(JavascriptParserErrorCode.syntaxError));
        expect(e.errorId, equals(errorIdSyntaxError));
        expect(
          e.toString(),
          equals(formatLocation(messageSyntaxError, e.line, e.column)),
        );
        expect(e.toString(), isNot(contains('SUPER_SECRET_IDENT')));
      }

      expect(
        () => loadJavascriptParserGrammar(version: 'unknown'),
        throwsA(isA<InvalidJavascriptParserVersionException>()),
      );
      expect(JavascriptParserErrorCode.values, hasLength(4));
      expect(formatLocation('msg', null, null), equals('msg'));
      expect(redactedPlaceholder, equals('<redacted>'));
      expect(invalidPlaceholder, equals('<invalid>'));
      expect(javascriptParserPackageVersion, equals('0.1.0'));
      expect(defaultJavascriptParserVersion, equals('javascript'));
    });

    test('Class 5: 200-case deterministic PRNG property test', () {
      final rng = Random(20261231);
      for (var i = 0; i < 200; i++) {
        final v = supportedJavascriptParserVersions[
            rng.nextInt(supportedJavascriptParserVersions.length)];
        final kw = (v == 'es1' || v == 'es3' || v == 'es5' || v == 'javascript')
            ? 'var'
            : 'let';
        final a = rng.nextInt(100);
        final b = rng.nextInt(100);
        final op = const <String>['+', '-', '*'][rng.nextInt(3)];
        final src = '$kw x$i = $a $op $b;';
        final ast = parseJavascript(src, version: v);
        expect(ast.ruleName, equals('program'));
      }
    });

    test('10,000-iteration hostile mutation fuzz loop', () {
      final rng = Random(0xf00d1337);
      const tokens = <String>[
        'let',
        'const',
        'var',
        'function',
        'return',
        'x',
        'y',
        '1',
        '2',
        '=',
        '+',
        '-',
        '*',
        '/',
        '!',
        '~',
        '++',
        '--',
        'typeof',
        'void',
        'delete',
        'await',
        'yield',
        '(',
        ')',
        '{',
        '}',
        '[',
        ']',
        ';',
        ',',
        '?',
        ':',
      ];
      for (var i = 0; i < 10000; i++) {
        final v = _modernVersions[i % _modernVersions.length];
        final len = rng.nextInt(14);
        final src = List<String>.generate(
            len, (_) => tokens[rng.nextInt(tokens.length)]).join(' ');
        try {
          final ast = parseJavascript(src, version: v);
          expect(ast.ruleName, equals('program'));
        } on JavascriptParserException {
          // Expected for malformed or deep streams.
        }
      }
    });
  });
}
