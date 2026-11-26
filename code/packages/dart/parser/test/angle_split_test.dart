/// Tests for contextual angle-bracket splitting (nested-generic
/// `>>`/`>>>` closers) and its backtrack-safe undo log.
library;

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

  group('splitAngleBracketRun', () {
    test('right shift splits into greater-than plus greater-than', () {
      final split = splitAngleBracketRun(
        tok('RIGHT_SHIFT', '>>', 1, 5),
        'GREATER_THAN',
      )!;
      final (consumed, remainder) = split;
      expect(consumed.type, 'GREATER_THAN');
      expect(consumed.value, '>');
      expect((consumed.line, consumed.column), (1, 5));
      expect(remainder.type, 'GREATER_THAN');
      expect(remainder.value, '>');
      expect((remainder.line, remainder.column), (1, 6));
    });

    test('unsigned shift splits into greater-than plus right shift', () {
      final split = splitAngleBracketRun(
        tok('UNSIGNED_RIGHT_SHIFT', '>>>'),
        'GREATER_THAN',
      )!;
      final (consumed, remainder) = split;
      expect((consumed.type, consumed.value), ('GREATER_THAN', '>'));
      expect((remainder.type, remainder.value), ('RIGHT_SHIFT', '>>'));
    });

    test('flags carriage follows the reference', () {
      final split = splitAngleBracketRun(
        const Token(
            type: 'RIGHT_SHIFT', value: '>>', line: 1, column: 1, flags: 7),
        'GREATER_THAN',
      )!;
      // Consumed keeps the original flags; the remainder is clean.
      expect(split.$1.flags, 7);
      expect(split.$2.flags, isNull);
    });

    test('declines anything but the greater-than pairing', () {
      expect(splitAngleBracketRun(tok('RIGHT_SHIFT', '>>'), 'RIGHT_SHIFT'),
          isNull);
      expect(splitAngleBracketRun(tok('NAME', 'x'), 'GREATER_THAN'), isNull);
      // Malformed shapes never split.
      expect(splitAngleBracketRun(tok('RIGHT_SHIFT', '>'), 'GREATER_THAN'),
          isNull);
      expect(splitAngleBracketRun(tok('RIGHT_SHIFT', '>='), 'GREATER_THAN'),
          isNull);
    });
  });

  group('GrammarParser angle splitting', () {
    test('one merged token satisfies two greater-than references', () {
      final parser = GrammarParser(
        [tok('RIGHT_SHIFT', '>>'), eof(1, 3)],
        grammar('pair = GREATER_THAN GREATER_THAN ;'),
      );
      final ast = parser.parse();
      expect(ast.ruleName, 'pair');
      expect(
        collectTokens(ast).map((t) => t.value).toList(),
        ['>', '>'],
      );
    });

    test('triple shift satisfies three greater-than references', () {
      final parser = GrammarParser(
        [tok('UNSIGNED_RIGHT_SHIFT', '>>>'), eof(1, 4)],
        grammar('trio = GREATER_THAN GREATER_THAN GREATER_THAN ;'),
      );
      final ast = parser.parse();
      expect(
        collectTokens(ast).map((t) => t.value).toList(),
        ['>', '>', '>'],
      );
    });

    test('real shift still matches a shift reference', () {
      final parser = GrammarParser(
        [tok('RIGHT_SHIFT', '>>'), eof(1, 3)],
        grammar('shift = RIGHT_SHIFT ;'),
      );
      final ast = parser.parse();
      expect(
        collectTokens(ast).map((t) => t.value).toList(),
        ['>>'],
      );
    });

    test('abandoned split is undone for the sibling arm', () {
      // Arm A splits the `>>` for a GREATER_THAN, then fails; arm B
      // must see the original merged token, not the split remainder.
      final parser = GrammarParser(
        [tok('RIGHT_SHIFT', '>>'), eof(1, 3)],
        grammar('''
          top = a | b ;
          a = GREATER_THAN NAME ;
          b = RIGHT_SHIFT ;
        '''),
      );
      final ast = parser.parse();
      final tokens = collectTokens(ast);
      expect(
        tokens.map((t) => t.value).toList(),
        ['>>'],
        reason: 'sibling arm must see the original merged token',
      );
      expect(tokens.single.type, 'RIGHT_SHIFT');
    });

    test('direct left recursion still grows past the seed', () {
      // The retry loop must stay active for left-recursive rules:
      // `1+2+3` grows from `1` to the full chain.
      final parser = GrammarParser(
        [
          tok('NUMBER', '1'),
          tok('PLUS', '+'),
          tok('NUMBER', '2'),
          tok('PLUS', '+'),
          tok('NUMBER', '3'),
          eof(1, 6),
        ],
        grammar('''
          top = expr ;
          expr = expr PLUS term | term ;
          term = NUMBER ;
        '''),
      );
      final ast = parser.parse();
      expect(
        collectTokens(ast).map((t) => t.value).toList(),
        ['1', '+', '2', '+', '3'],
      );
    });

    test('mutual recursion terminates and parses its base case', () {
      // s = a A | B ; a = s C | D is cyclic: the analysis fixpoint
      // must terminate on it, and the base case must still parse.
      // (Full indirect growth is a known engine limitation, unchanged
      // by the gating: it fails identically with the loop always on.)
      final parser = GrammarParser(
        [tok('NAME', 'b'), eof(1, 2)],
        grammar('''
          top = s ;
          s = a capA | capB ;
          a = s capC | capD ;
          capA = NAME ;
          capB = NAME ;
          capC = NAME ;
          capD = NAME ;
        '''),
      );
      final ast = parser.parse();
      expect(
        collectTokens(ast).map((t) => t.value).toList(),
        ['b'],
      );
    });

    test('left-recursive growth composes with splitting', () {
      // `a >>` grows from `a` to `a` + two closers split out of the
      // merged token. Fails if the loop is skipped for left-recursive
      // rules (growth never happens) or if splits leak across the
      // retry boundary.
      final parser = GrammarParser(
        [tok('NAME', 'a'), tok('RIGHT_SHIFT', '>>'), eof(1, 3)],
        grammar('''
          top = g ;
          g = g GREATER_THAN GREATER_THAN | NAME ;
        '''),
      );
      final ast = parser.parse();
      expect(
        collectTokens(ast).map((t) => '${t.type}:${t.value}').toList(),
        ['NAME:a', 'GREATER_THAN:>', 'GREATER_THAN:>'],
      );
    });

    test('lookahead splits leave no trace', () {
      // A lookahead that splits must not mutate the stream: the real
      // match afterwards sees the original token.
      final parser = GrammarParser(
        [tok('RIGHT_SHIFT', '>>'), eof(1, 3)],
        grammar('''
          top = &GREATER_THAN RIGHT_SHIFT ;
        '''),
      );
      final ast = parser.parse();
      expect(
        collectTokens(ast).map((t) => t.value).toList(),
        ['>>'],
      );
    });
  });
}
