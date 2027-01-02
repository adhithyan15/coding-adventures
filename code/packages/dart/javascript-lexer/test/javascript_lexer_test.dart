import 'dart:math';

import 'package:coding_adventures_javascript_lexer/coding_adventures_javascript_lexer.dart';
import 'package:test/test.dart';

const List<String> _modeVersions = <String>[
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

String _types(String source, String version) =>
    tokenizeJavascript(source, version: version).map((t) => t.type).join(' ');

int _lexUnterminated(String version, int n) {
  final sw = Stopwatch()..start();
  final tokens = tokenizeJavascript('`\${${'}' * n}', version: version);
  sw.stop();
  expect(tokens.length, equals(n + 2));
  expect(tokens.first.type, equals('TEMPLATE_HEAD'));
  for (var i = 1; i <= n; i++) {
    expect(tokens[i].type, equals('RBRACE'));
  }
  expect(tokens.last.type, equals('EOF'));
  return sw.elapsedMilliseconds;
}

void main() {
  group('Version Resolution & Public API', () {
    test('Resolves default, canonical editions, and es6 alias', () {
      expect(resolveJavascriptVersion(), equals('javascript'));
      expect(resolveJavascriptVersion(''), equals('javascript'));
      expect(resolveJavascriptVersion('  JavaScript  '), equals('javascript'));
      expect(resolveJavascriptVersion('es6'), equals('es2015'));
      expect(resolveJavascriptVersion('ES6'), equals('es2015'));
      for (final version in supportedJavascriptVersions) {
        expect(resolveJavascriptVersion(version), equals(version));
        expect(
            resolveJavascriptVersion(version.toUpperCase()), equals(version));
      }
    });

    test('Aliases and lexer wrapper produce identical token streams', () {
      const sample = 'let total = 1 + 2;';
      final lexerA = createJavascriptLexer(sample);
      final lexerB = createJavaScriptLexer(sample, version: 'es2025');
      expect(lexerA.version, equals('javascript'));
      expect(lexerB.version, equals('es2025'));

      final fromLexer = lexerA.tokenize();
      final fromFn1 = tokenizeJavascript(sample);
      final fromFn2 = tokenizeJavaScript(sample);
      final fromFn3 = tokenizeJavascriptLexer(sample);

      expect(fromFn1.map((t) => t.type), equals(fromLexer.map((t) => t.type)));
      expect(fromFn2.map((t) => t.type), equals(fromLexer.map((t) => t.type)));
      expect(fromFn3.map((t) => t.type), equals(fromLexer.map((t) => t.type)));
      expect(fromLexer.last.type, equals('EOF'));
      expect(() => (fromFn1 as dynamic).add(fromFn1.first),
          throwsUnsupportedError);
    });

    test('Tokenizes representative constructs across all 15 editions', () {
      expect(
        tokenizeJavascript('var x = 1 + 2;', version: 'es1')
            .map((t) => t.type)
            .toList(),
        containsAllInOrder([
          'KEYWORD',
          'NAME',
          'EQUALS',
          'NUMBER',
          'PLUS',
          'NUMBER',
          'SEMICOLON',
          'EOF'
        ]),
      );
      expect(
        tokenizeJavascript('var x = 1 === 1;', version: 'es3')
            .map((t) => t.type)
            .toList(),
        contains('STRICT_EQUALS'),
      );
      expect(
        tokenizeJavascript('var x = { a: 1 };', version: 'es5')
            .map((t) => t.type)
            .toList(),
        containsAll(['LBRACE', 'RBRACE']),
      );
      for (final version in _modeVersions) {
        final tokens =
            tokenizeJavascript('const fn = (a) => a + 1;', version: version);
        expect(tokens.last.type, equals('EOF'));
        expect(tokens.map((t) => t.type), contains('ARROW'));
      }
      expect(
        tokenizeJavascript('const x = a?.b ?? 1;', version: 'es2020')
            .map((t) => t.type),
        containsAll(['OPTIONAL_CHAIN', 'NULLISH_COALESCE']),
      );
      expect(
        tokenizeJavascript('let x = 1; x ??= 2;', version: 'es2021')
            .map((t) => t.type),
        contains('NULLISH_COALESCE_EQUALS'),
      );
    });
  });

  group('bare RBRACE in a template mode (#21923)', () {
    test('switches to div, so a following /x/ is division, not a regex', () {
      for (final v in _modeVersions) {
        expect(
          '$v ${_types(r'`${ } /x/', v)}',
          equals('$v TEMPLATE_HEAD RBRACE SLASH NAME SLASH EOF'),
        );
        expect(
          '$v ${_types(r'`${ a } /x/', v)}',
          equals('$v TEMPLATE_HEAD NAME RBRACE SLASH NAME SLASH EOF'),
        );
      }
    });

    test('leaves valid templates unchanged', () {
      const cases = <(String, String)>[
        (r'`${a}`', 'TEMPLATE_HEAD NAME TEMPLATE_TAIL EOF'),
        (r'`${}`', 'TEMPLATE_HEAD TEMPLATE_TAIL EOF'),
        (
          r'`x${a}y${b}z`',
          'TEMPLATE_HEAD NAME TEMPLATE_MIDDLE NAME TEMPLATE_TAIL EOF',
        ),
        (
          r'`${a}${b}`',
          'TEMPLATE_HEAD NAME TEMPLATE_MIDDLE NAME TEMPLATE_TAIL EOF',
        ),
        (r'`${a}` / 2', 'TEMPLATE_HEAD NAME TEMPLATE_TAIL SLASH NUMBER EOF'),
        (
          r'x = `${a}`; y = /re/g',
          'NAME EQUALS TEMPLATE_HEAD NAME TEMPLATE_TAIL SEMICOLON NAME EQUALS REGEX EOF',
        ),
        (r'f`x${a}y`', 'NAME TEMPLATE_HEAD NAME TEMPLATE_TAIL EOF'),
      ];
      for (final v in _modeVersions) {
        for (final (source, want) in cases) {
          expect(
            '$v $source ${_types(source, v)}',
            equals('$v $source $want'),
          );
        }
      }
    });

    test('lexes `\${ followed by 40,000 braces in linear time', () {
      for (final v in _modeVersions) {
        final probe = _lexUnterminated(v, 40000);
        expect(probe, lessThan(3000),
            reason: 'Quadratic template scan regression in $v: ${probe}ms');
      }
    });
  });

  group('Standing Rule #20 & 5-Class Security Showcase', () {
    test('Class 1 (CWE-400): Rejects source exceeding 1 MB ceiling', () {
      final oversized = 'a' * (maxSourceLength + 1);
      try {
        tokenizeJavascript(oversized, version: 'SECRET_VERSION');
        fail('Expected InvalidJavascriptSourceException');
      } on InvalidJavascriptSourceException catch (e) {
        expect(e.errorCode, equals(JavascriptLexerErrorCode.invalidSource));
        expect(e.errorId, equals(errorIdInvalidSource));
        expect(e.toString(), equals(messageSourceTooLarge));
        expect(e.toString(), isNot(contains('SECRET_VERSION')));
      }
    });

    test('Class 2 (CWE-400): Rejects lone and reversed UTF-16 surrogates', () {
      final inputs = <String>[
        String.fromCharCode(0xD800),
        String.fromCharCode(0xDC00),
        'let x = "${String.fromCharCode(0xDC00)}${String.fromCharCode(0xD800)}";',
      ];
      for (final bad in inputs) {
        try {
          JavascriptLexer(bad, version: 'bad_ver');
          fail('Expected InvalidJavascriptSourceException');
        } on InvalidJavascriptSourceException catch (e) {
          expect(e.errorCode, equals(JavascriptLexerErrorCode.invalidSource));
          expect(e.toString(), equals(messageInvalidSurrogates));
        }
      }
    });

    test('Class 3 (CWE-209): Exceptions never echo caller source or versions',
        () {
      const secretVersion = 'es9999_SUPER_SECRET_TOKEN';
      try {
        resolveJavascriptVersion(secretVersion);
        fail('Expected InvalidJavascriptVersionException');
      } on InvalidJavascriptVersionException catch (e) {
        expect(e.errorCode, equals(JavascriptLexerErrorCode.invalidVersion));
        expect(e.errorId, equals(errorIdInvalidVersion));
        expect(e.toString(), equals(messageInvalidVersion));
        expect(e.toString(), isNot(contains(secretVersion)));
      }

      const secretSource = 'let x = \u0001SUPER_SECRET_PAYLOAD;';
      try {
        tokenizeJavascript(secretSource, version: 'es2025');
        fail('Expected JavascriptLexicalException');
      } on JavascriptLexicalException catch (e) {
        expect(e.errorCode, equals(JavascriptLexerErrorCode.lexicalError));
        expect(e.errorId, equals(errorIdLexicalError));
        expect(e.line, isNotNull);
        expect(e.column, isNotNull);
        expect(
          e.toString(),
          equals(formatLocation(messageLexicalError, e.line, e.column)),
        );
        expect(e.toString(), isNot(contains('SUPER_SECRET_PAYLOAD')));
      }
    });

    test('Class 4: Unrecognized edition rejected across all entrypoints', () {
      expect(
        () => createJavascriptLexer('var x = 1;', version: 'es2'),
        throwsA(isA<InvalidJavascriptVersionException>()),
      );
      expect(
        () => loadJavascriptTokenGrammar(version: 'es4'),
        throwsA(isA<InvalidJavascriptVersionException>()),
      );
      expect(
        () => tokenizeJavascript('var x = 1;', version: 'es2099'),
        throwsA(isA<InvalidJavascriptVersionException>()),
      );
      expect(JavascriptLexerErrorCode.values, hasLength(3));
      expect(formatLocation('msg', null, null), equals('msg'));
      expect(redactedPlaceholder, equals('<redacted>'));
      expect(invalidPlaceholder, equals('<invalid>'));
      expect(javascriptLexerPackageVersion, equals('0.1.0'));
      expect(defaultJavascriptVersion, equals('javascript'));
    });

    test('Class 5: 200-case deterministic PRNG property test', () {
      final rng = Random(20261231);
      const atoms = <String>[
        'var',
        'x',
        'y',
        'fn',
        '1',
        '42',
        '"str"',
        'true',
        'false',
        'null',
        '+',
        '-',
        '*',
        '/x/',
        '=',
        '===',
        ';',
        '(',
        ')',
        '{',
        '}',
        '[',
        ']',
        ',',
        ' ',
      ];
      for (var i = 0; i < 200; i++) {
        final version = supportedJavascriptVersions[
            rng.nextInt(supportedJavascriptVersions.length)];
        final count = rng.nextInt(20) + 1;
        final src = List<String>.generate(
            count, (_) => atoms[rng.nextInt(atoms.length)]).join(' ');
        final tokens = tokenizeJavascript(src, version: version);
        expect(tokens, isNotEmpty);
        expect(tokens.last.type, equals('EOF'));
      }
    });

    test('10,000-iteration hostile mutation fuzz loop', () {
      final rng = Random(0x5eed1337);
      const alphabet =
          'abcdefghijklmnopqrstuvwxyz0123456789 \t\n+-*/=(){}[];,\'"`\\\$?!&|<>@#~';
      for (var i = 0; i < 10000; i++) {
        final version = _modeVersions[i % _modeVersions.length];
        final len = rng.nextInt(24);
        final buf = StringBuffer();
        for (var j = 0; j < len; j++) {
          buf.write(alphabet[rng.nextInt(alphabet.length)]);
        }
        try {
          final tokens = tokenizeJavascript(buf.toString(), version: version);
          expect(tokens.last.type, equals('EOF'));
        } on JavascriptLexerException {
          // Expected for malformed/unterminated fragments.
        }
      }
    });
  });
}
