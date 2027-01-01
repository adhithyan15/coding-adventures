import 'dart:math';

import 'package:coding_adventures_dartmouth_basic_lexer/dartmouth_basic_lexer.dart';
import 'package:coding_adventures_dartmouth_basic_parser/dartmouth_basic_parser.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:test/test.dart';

String _describeSealed(DartmouthBasicParseException error) => switch (error) {
      SourceTooLargeBasicException() => 'sourceTooLarge',
      InvalidSurrogatesBasicException() => 'invalidSurrogates',
      LexicalErrorBasicException() => 'lexicalError',
      TokenCountExceededBasicException() => 'tokenCountExceeded',
      NestingTooDeepBasicException() => 'nestingTooDeep',
      SyntaxErrorBasicException() => 'syntaxError',
    };

void main() {
  group('Standing Rule #20 sealed exceptions and API wrappers', () {
    test('all variants are closed and payload-blind', () {
      const variants = <DartmouthBasicParseException>[
        DartmouthBasicParseException.sourceTooLarge(),
        DartmouthBasicParseException.invalidSurrogates(),
        DartmouthBasicParseException.lexicalError(),
        DartmouthBasicParseException.tokenCountExceeded(),
        DartmouthBasicParseException.nestingTooDeep(),
        DartmouthBasicParseException.syntaxError(),
      ];
      for (final err in variants) {
        expect(err.toString(), startsWith('$exceptionPrefix[${err.code}]: '));
        expect(_describeSealed(err), equals(err.kind.name));
      }
    });

    test('factory helpers and grammar loader work consistently', () {
      final grammar = loadDartmouthBasicParserGrammar();
      expect(grammar.rules, isNotEmpty);

      final parser = createDartmouthBasicParser('10 END\n');
      expect(parser.parse().ruleName, equals('program'));

      final tokens = tokenizeDartmouthBasic('10 LET X = 42\n');
      final fromTokens = createDartmouthBasicParserFromTokens(tokens);
      expect(fromTokens.parse().ruleName, equals('program'));
      expect(parseDartmouthBasicTokens(tokens).ruleName, equals('program'));
    });
  });

  group('5-Class Security Showcase', () {
    test('1. source length cap rejects oversized input before lexing', () {
      final oversized = ' ' * (maxSourceLength + 1);
      expect(
        () => parseDartmouthBasic(oversized),
        throwsA(isA<SourceTooLargeBasicException>()),
      );
    });

    test('2. UTF-16 scalar validation rejects lone surrogates', () {
      expect(
        parseDartmouthBasic('10 PRINT "\u{1F389}"\n').ruleName,
        equals('program'),
      );
      for (final bad in <String>[
        '10 PRINT "\uD800"\n',
        '10 PRINT "\uD800',
        '10 PRINT "\uDC00"\n',
      ]) {
        expect(
          () => parseDartmouthBasic(bad),
          throwsA(isA<InvalidSurrogatesBasicException>()),
        );
      }
    });

    test('3. token count cap and paren/caret/minus depth guards', () {
      final tooManyTokens = List<Token>.generate(
        maxTokenCount + 1,
        (i) => Token(type: tokenTypeNumber, value: '1', line: 1, column: i + 1),
      );
      expect(
        () => parseDartmouthBasicTokens(tooManyTokens),
        throwsA(isA<TokenCountExceededBasicException>()),
      );

      // Deep paren nesting caught by _validateTokens (> 128).
      final deepParens =
          '10 LET X = ${'(' * (maxNestingDepth + 2)}1${')' * (maxNestingDepth + 2)}\n';
      expect(
        () => parseDartmouthBasic(deepParens),
        throwsA(isA<NestingTooDeepBasicException>()),
      );

      // Moderate paren nesting caught by GrammarDepthExceededError -> nestingTooDeep.
      final ruleDeepParens = '10 LET X = ${'(' * 60}1${')' * 60}\n';
      expect(
        () => parseDartmouthBasic(ruleDeepParens),
        throwsA(isA<NestingTooDeepBasicException>()),
      );

      // Deep right-recursive CARET chain (> 128).
      final deepCarets =
          '10 LET X = ${List.filled(maxNestingDepth + 2, '2').join('^')}\n';
      expect(
        () => parseDartmouthBasic(deepCarets),
        throwsA(isA<NestingTooDeepBasicException>()),
      );

      // Deep consecutive unary MINUS chain (> 128).
      final deepMinus = '10 LET X = ${'-' * (maxNestingDepth + 2)}1\n';
      expect(
        () => parseDartmouthBasic(deepMinus),
        throwsA(isA<NestingTooDeepBasicException>()),
      );

      // Wide non-nested chains do NOT false-positive.
      final widePowers = '10 LET X = ${List.filled(150, '2^3').join(' + ')}\n';
      expect(parseDartmouthBasic(widePowers).ruleName, equals('program'));

      final wideSubtractions =
          '10 LET X = ${List.filled(150, '1').join('-')}\n';
      expect(
        parseDartmouthBasic(wideSubtractions).ruleName,
        equals('program'),
      );

      // Nested parens restore outer caret chain cleanly.
      final nestedParenPower = '10 LET X = (2^3)^4\n';
      expect(
        parseDartmouthBasic(nestedParenPower).ruleName,
        equals('program'),
      );

      // Unmatched RPAREN in direct token stream fails as syntaxError.
      final strayRparen = <Token>[
        Token(type: 'LINE_NUM', value: '10', line: 1, column: 1),
        Token(type: 'KEYWORD', value: 'LET', line: 1, column: 4),
        Token(type: tokenTypeName, value: 'X', line: 1, column: 8),
        Token(type: 'EQ', value: '=', line: 1, column: 10),
        Token(type: tokenTypeRParen, value: ')', line: 1, column: 12),
        Token(type: tokenTypeNewline, value: '\n', line: 1, column: 13),
        Token(type: tokenTypeEof, value: '', line: 2, column: 1),
      ];
      expect(
        () => parseDartmouthBasicTokens(strayRparen),
        throwsA(isA<SyntaxErrorBasicException>()),
      );

      // Bare trailing newline after valid line fails as syntaxError.
      expect(
        () => parseDartmouthBasic('10 END\n\n'),
        throwsA(isA<SyntaxErrorBasicException>()),
      );
    });

    test('4. zero payload reflection on lexical and syntax errors', () {
      const canary = 'CANARY_BASIC_SECRET_8822';
      for (final bad in <String>[
        '10 $canary = 1\n',
        '10 LET X = "$canary" @\n',
      ]) {
        try {
          parseDartmouthBasic(bad);
          fail('Expected DartmouthBasicParseException');
        } on DartmouthBasicParseException catch (err) {
          expect(err.message.contains(canary), isFalse);
          expect(err.toString().contains(canary), isFalse);
        }
      }
    });

    test('5. cross-call state isolation and immutable token view', () {
      final mutable = List<Token>.from(tokenizeDartmouthBasic('10 END\n'));
      final parser = DartmouthBasicParser.fromTokens(mutable);
      mutable.clear();
      expect(parser.tokens, isNotEmpty);
      expect(parser.parse().ruleName, equals('program'));
      expect(parser.parse().ruleName, equals('program'));
      expect(
        () => parser.tokens.clear(),
        throwsUnsupportedError,
      );
    });
  });

  group('PRNG property tests & fuzz loop', () {
    test('200-case deterministic PRNG generated BASIC programs parse cleanly',
        () {
      final rng = Random(20270102);
      const vars = <String>['A', 'B', 'X', 'Y', 'I'];
      const nums = <String>['0', '1', '2', '3.14', '10'];
      const relops = <String>['=', '<', '>', '<=', '>=', '<>'];

      String expr(int depth) {
        if (depth <= 0) {
          return rng.nextBool()
              ? vars[rng.nextInt(vars.length)]
              : nums[rng.nextInt(nums.length)];
        }
        switch (rng.nextInt(5)) {
          case 0:
            return '${expr(depth - 1)} + ${expr(depth - 1)}';
          case 1:
            return '${expr(depth - 1)} * ${expr(depth - 1)}';
          case 2:
            return '${expr(depth - 1)} ^ ${expr(depth - 1)}';
          case 3:
            return '(${expr(depth - 1)})';
          default:
            return 'SIN(${expr(depth - 1)})';
        }
      }

      for (var i = 0; i < 200; i += 1) {
        final lineCount = 1 + rng.nextInt(5);
        final sb = StringBuffer();
        for (var l = 0; l < lineCount; l += 1) {
          final ln = (l + 1) * 10;
          final v = vars[rng.nextInt(vars.length)];
          switch (rng.nextInt(7)) {
            case 0:
              sb.writeln('$ln LET $v = ${expr(2)}');
              break;
            case 1:
              sb.writeln('$ln PRINT "V", ${expr(1)}');
              break;
            case 2:
              final op = relops[rng.nextInt(relops.length)];
              sb.writeln(
                  '$ln IF $v $op ${nums[rng.nextInt(nums.length)]} THEN $ln');
              break;
            case 3:
              sb.writeln('$ln REM RANDOM COMMENT $i');
              break;
            case 4:
              sb.writeln('$ln GOTO $ln');
              break;
            case 5:
              sb.writeln('$ln DATA 1, "OK", 2.5');
              break;
            default:
              sb.writeln('$ln END');
              break;
          }
        }
        final ast = parseDartmouthBasic(sb.toString());
        expect(ast.ruleName, equals('program'));
        expect(
          ast.children
              .where((c) => c is ASTNode && c.ruleName == 'line')
              .length,
          equals(lineCount),
        );
      }
    });

    test('10,000-iteration deterministic mutation fuzz loop', () {
      final rng = Random(777777);
      const chunks = <String>[
        '10 ',
        'LET ',
        'X',
        '=',
        '2',
        '^',
        '-',
        '(',
        ')',
        'PRINT ',
        'REM ',
        'END',
        '\n',
        '"A"',
        '@',
        '\uD800',
        '\uDC00',
      ];
      for (var i = 0; i < 10000; i += 1) {
        final count = rng.nextInt(12);
        final sb = StringBuffer();
        for (var j = 0; j < count; j += 1) {
          sb.write(chunks[rng.nextInt(chunks.length)]);
        }
        try {
          parseDartmouthBasic(sb.toString());
        } on DartmouthBasicParseException catch (err) {
          expect(err.code, isNotEmpty);
        }
      }
    });
  });
}
