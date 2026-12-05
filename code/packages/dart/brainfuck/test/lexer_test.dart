/// Port of the reference `brainfuck` lexer suite (17 tests).
library;

import 'package:coding_adventures_brainfuck/brainfuck.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:test/test.dart';

/// The type names of the non-EOF tokens in [tokens].
List<String> names(List<Token> tokens) => [
      for (final t in tokens)
        if (t.type != 'EOF') t.type,
    ];

/// The raw values of the non-EOF tokens in [tokens].
List<String> values(List<Token> tokens) => [
      for (final t in tokens)
        if (t.type != 'EOF') t.value,
    ];

void main() {
  group('commands', () {
    test('right token', () {
      final n = names(tokenizeBrainfuck('>'));
      expect(n.length, equals(1));
      expect(n[0], equals('RIGHT'));
    });

    test('left token', () {
      final n = names(tokenizeBrainfuck('<'));
      expect(n.length, equals(1));
      expect(n[0], equals('LEFT'));
    });

    test('inc token', () {
      final n = names(tokenizeBrainfuck('+'));
      expect(n.length, equals(1));
      expect(n[0], equals('INC'));
    });

    test('dec token', () {
      final n = names(tokenizeBrainfuck('-'));
      expect(n.length, equals(1));
      expect(n[0], equals('DEC'));
    });

    test('output token', () {
      final n = names(tokenizeBrainfuck('.'));
      expect(n.length, equals(1));
      expect(n[0], equals('OUTPUT'));
    });

    test('input token', () {
      final n = names(tokenizeBrainfuck(','));
      expect(n.length, equals(1));
      expect(n[0], equals('INPUT'));
    });

    test('loop start token', () {
      final n = names(tokenizeBrainfuck('['));
      expect(n.length, equals(1));
      expect(n[0], equals('LOOP_START'));
    });

    test('loop end token', () {
      final n = names(tokenizeBrainfuck(']'));
      expect(n.length, equals(1));
      expect(n[0], equals('LOOP_END'));
    });

    test('all eight commands', () {
      final tokens = tokenizeBrainfuck('><+-.,[]{');
      // The '{' is a comment (not a command), silently skipped.
      expect(
          names(tokens),
          equals([
            'RIGHT',
            'LEFT',
            'INC',
            'DEC',
            'OUTPUT',
            'INPUT',
            'LOOP_START',
            'LOOP_END',
          ]));
    });
  });

  group('comments and positions', () {
    test('comment skipping', () {
      final tokens =
          tokenizeBrainfuck('+ increment the pointer - decrement it');
      expect(names(tokens), equals(['INC', 'DEC']));
    });

    test('multiline comment skipping', () {
      final tokens =
          tokenizeBrainfuck('++\n  increment twice\n>>\n  move right twice');
      expect(names(tokens), equals(['INC', 'INC', 'RIGHT', 'RIGHT']));
    });

    test('line col tracking', () {
      final tokens = tokenizeBrainfuck('+');
      final first = tokens.firstWhere((t) => t.type != 'EOF');
      expect(first.line, equals(1));
      expect(first.column, equals(1));
    });

    test('empty source', () {
      final tokens = tokenizeBrainfuck('');
      expect(tokens.length, equals(1));
      expect(tokens[0].type, equals('EOF'));
    });

    test('comments only', () {
      final tokens = tokenizeBrainfuck('hello this is all a comment');
      expect(names(tokens), isEmpty,
          reason: 'Comments-only source should have no command tokens');
      expect(tokens.last.type, equals('EOF'));
    });
  });

  group('programs and factory', () {
    test('canonical program', () {
      final tokens = tokenizeBrainfuck('++[>+<-]');
      expect(
          names(tokens),
          equals([
            'INC',
            'INC',
            'LOOP_START',
            'RIGHT',
            'INC',
            'LEFT',
            'DEC',
            'LOOP_END',
          ]));
      expect(values(tokens), equals(['+', '+', '[', '>', '+', '<', '-', ']']));
    });

    test('create lexer', () {
      final lexer = createBrainfuckLexer('+');
      final tokens = lexer.tokenize();
      expect(tokens.length, equals(2));
      expect(tokens.last.type, equals('EOF'));
    });

    test('annotated program', () {
      final tokens =
          tokenizeBrainfuck('++ two increments [loop body >+<-] done');
      expect(
          names(tokens),
          equals([
            'INC',
            'INC',
            'LOOP_START',
            'RIGHT',
            'INC',
            'LEFT',
            'DEC',
            'LOOP_END',
          ]));
    });
  });
}
