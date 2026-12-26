import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:test/test.dart';

void main() {
  Token tok(String type, String value, [int line = 1, int column = 1]) {
    return Token(type: type, value: value, line: line, column: column);
  }

  Token eof([int line = 1, int column = 1]) {
    return Token(type: 'EOF', value: '', line: line, column: column);
  }

  ParserGrammar grammar(String source) => parseParserGrammar(source);

  group('GrammarParser', () {
    test('parses JSON-like structures into AST nodes', () {
      final parser = GrammarParser(
        [
          tok('LBRACE', '{'),
          tok('STRING', 'name', 1, 2),
          tok('COLON', ':', 1, 8),
          tok('STRING', 'Alice', 1, 10),
          tok('RBRACE', '}', 1, 17),
          eof(1, 18),
        ],
        grammar('''
          value = object | STRING ;
          object = LBRACE pair RBRACE ;
          pair = STRING COLON value ;
        '''),
      );

      final ast = parser.parse();

      expect(ast.ruleName, 'value');
      expect(findNodes(ast, 'object'), hasLength(1));
      expect(findNodes(ast, 'pair'), hasLength(1));
      expect(collectTokens(ast, type: 'STRING').map((token) => token.value), [
        'name',
        'Alice',
      ]);
      expect(ast.startLine, 1);
      expect(ast.startColumn, 1);
      expect(ast.endLine, 1);
      expect(ast.endColumn, 17);
    });

    test('skips insignificant newlines', () {
      final parser = GrammarParser([
        tok('NEWLINE', '\n'),
        tok('NUMBER', '42', 2, 1),
        eof(2, 3),
      ], grammar('value = NUMBER ;'));

      final ast = parser.parse();
      expect(ast.ruleName, 'value');
      expect(getLeafToken(ast), isNotNull);
      expect(getLeafToken(ast)!.value, '42');
    });

    test('treats newlines as significant when grammar references them', () {
      final parser = GrammarParser([
        tok('NUMBER', '1'),
        tok('NEWLINE', '\n', 1, 2),
        tok('NUMBER', '2', 2, 1),
        eof(2, 2),
      ], grammar('program = NUMBER NEWLINE NUMBER ;'));

      final ast = parser.parse();
      expect(ast.ruleName, 'program');
      expect(collectTokens(ast).map((token) => token.type), [
        'NUMBER',
        'NEWLINE',
        'NUMBER',
      ]);
    });

    test('matches literal tokens by value', () {
      final parser = GrammarParser([
        tok('KEYWORD', 'let'),
        tok('NAME', 'answer', 1, 5),
        eof(1, 11),
      ], grammar('binding = "let" NAME ;'));

      final ast = parser.parse();
      expect(ast.ruleName, 'binding');
      expect(collectTokens(ast).map((token) => token.value), ['let', 'answer']);
    });

    test('walkAST can rewrite nodes', () {
      final parser = GrammarParser([
        tok('NUMBER', '42', 3, 4),
        eof(3, 6),
      ], grammar('value = NUMBER ;'));

      final ast = parser.parse();
      final rewritten = walkAST(
        ast,
        ASTVisitor(
          leave: (node, _) {
            if (node.ruleName == 'value') {
              return ASTNode(
                ruleName: 'literal',
                children: node.children,
                startLine: node.startLine,
                startColumn: node.startColumn,
                endLine: node.endLine,
                endColumn: node.endColumn,
              );
            }
            return null;
          },
        ),
      );

      expect(rewritten.ruleName, 'literal');
      expect(collectTokens(rewritten).single.value, '42');
    });

    test('reports parse errors with the furthest token', () {
      final parser = GrammarParser([
        tok('LBRACKET', '[', 4, 1),
        tok('NUMBER', '1', 4, 2),
        tok('COMMA', ',', 4, 3),
        tok('RBRACKET', ']', 4, 4),
        eof(4, 5),
      ], grammar('array = LBRACKET NUMBER COMMA NUMBER RBRACKET ;'));

      expect(
        () => parser.parse(),
        throwsA(
          isA<GrammarParseError>().having(
            (error) => error.token?.column,
            'token column',
            4,
          ),
        ),
      );
    });
  });

  group('GrammarParser engine paths', () {
    test('pre-parse and post-parse hooks run in order', () {
      final parser = GrammarParser(
        [tok('NUMBER', '1'), eof()],
        grammar('value = NAME ;'),
      )
        ..addPreParse((tokens) => [
              for (final t in tokens)
                t.type == 'NUMBER'
                    ? Token(
                        type: 'NAME',
                        value: 'x',
                        line: t.line,
                        column: t.column)
                    : t,
            ])
        ..addPostParse((ast) => ast.copyWith(ruleName: 'renamed'));
      final ast = parser.parse();
      expect(ast.ruleName, 'renamed');
      expect(collectTokens(ast).single.value, 'x');
    });

    test('an empty grammar is an error', () {
      expect(
        () => GrammarParser([eof()], ParserGrammar(rules: const [])).parse(),
        throwsA(isA<GrammarParseError>()
            .having((e) => e.message, 'message', 'Grammar has no rules')
            .having((e) => e.toString(), 'toString',
                'Parse error: Grammar has no rules')),
      );
    });

    test('leftover tokens are reported', () {
      final g = grammar('value = NUMBER ;');
      expect(
        () =>
            GrammarParser([tok('NUMBER', '1'), tok('NUMBER', '2')], g).parse(),
        throwsA(isA<GrammarParseError>()
            .having((e) => e.message, 'message', 'Unexpected token: "2"')),
      );
      // Trailing newlines are skipped before the leftover check.
      final ast =
          GrammarParser([tok('NUMBER', '1'), tok('NEWLINE', '\n'), eof()], g)
              .parse();
      expect(ast.ruleName, 'value');
    });

    test('leftover tokens report the furthest expectation', () {
      final g = grammar('value = NUMBER [ PLUS NUMBER ] ;');
      expect(
        () => GrammarParser(
                [tok('NUMBER', '1'), tok('PLUS', '+'), tok('NAME', 'x'), eof()],
                g)
            .parse(),
        throwsA(isA<GrammarParseError>()
            .having((e) => e.message, 'message', 'Expected NUMBER, got "x"')),
      );
    });

    test('repetitions, separators and literals', () {
      final g = grammar('list = { NUMBER }+ ";" { NAME // COMMA }+ "end" ;');
      final ast = GrammarParser([
        tok('NUMBER', '1'),
        tok('NUMBER', '2'),
        tok('SEMI', ';'),
        tok('NEWLINE', '\n'),
        tok('NAME', 'a'),
        tok('COMMA', ','),
        tok('NAME', 'b'),
        tok('NEWLINE', '\n'),
        tok('KEYWORD', 'end'),
        eof(),
      ], g)
          .parse();
      expect(collectTokens(ast).map((t) => t.value).join(), '12;a,bend');
      expect(
        () => GrammarParser(
                [tok('NUMBER', '1'), tok('SEMI', ';'), tok('NAME', 'a'), eof()],
                g)
            .parse(),
        throwsA(isA<GrammarParseError>()
            .having((e) => e.message, 'message', contains('"end"'))),
      );
    });

    test('a separator with nothing after it is left unconsumed', () {
      final g = grammar('items = { NAME // COMMA } [ COMMA ] ;');
      final ast = GrammarParser([tok('NAME', 'a'), tok('COMMA', ','), eof()], g)
          .parse();
      expect(collectTokens(ast).map((t) => t.type), ['NAME', 'COMMA']);
    });

    test('trace mode reports each rule attempt', () {
      final lines = StringBuffer();
      GrammarParser(
        [tok('NUMBER', '1'), eof()],
        grammar('value = word | NUMBER ; word = NAME ;'),
        options: GrammarParserOptions(trace: true, traceWriter: lines.write),
      ).parse();
      expect(
        lines.toString(),
        '[TRACE] rule \'value\' at token 0 (NUMBER "1") -> '
        '[TRACE] rule \'word\' at token 0 (NUMBER "1") -> fail\n'
        'match\n',
      );
      // Without a writer, tracing is silent.
      expect(
        GrammarParser([tok('NUMBER', '1'), eof()], grammar('v = NUMBER ;'),
                options: const GrammarParserOptions(trace: true))
            .parse()
            .ruleName,
        'v',
      );
    });

    test('newlinesSignificant reflects the grammar', () {
      expect(
          GrammarParser([eof()], grammar('v = NUMBER ;')).newlinesSignificant,
          isFalse);
      expect(
          GrammarParser([eof()], grammar('v = NUMBER NEWLINE ;'))
              .newlinesSignificant,
          isTrue);
    });
  });
}
