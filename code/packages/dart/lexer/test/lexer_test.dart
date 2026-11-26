import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_lexer/src/messages.dart';
import 'package:test/test.dart';

void main() {
  List<String> types(List<Token> tokens) => tokens.map((token) => token.type).toList();
  List<String> values(List<Token> tokens) => tokens.map((token) => token.value).toList();

  group('token cv', () {
    test('cv defaults null and participates in equality', () {
      const plain =
          Token(type: 'NAME', value: 'x', line: 1, column: 1);
      const stamped = Token(
          type: 'NAME', value: 'x', line: 1, column: 1, cv: 'a3f1.1');
      expect(plain.cv, isNull);
      expect(stamped.cv, 'a3f1.1');
      expect(plain == stamped, isFalse);
      expect(stamped == stamped, isTrue);
      expect(stamped.hashCode, stamped.hashCode);
      // toString deliberately omits cv (pinned shape).
      expect('$stamped', contains('flags: null'));
      expect('$stamped'.contains('a3f1'), isFalse);
    });
  });

  group('tokenize', () {
    test('tokenizes a simple assignment', () {
      final tokens = tokenize('x = 1 + 2');
      expect(types(tokens), ['NAME', 'EQUALS', 'NUMBER', 'PLUS', 'NUMBER', 'EOF']);
      expect(values(tokens), ['x', '=', '1', '+', '2', '']);
    });

    test('tokenizes strings and escapes', () {
      final tokens = tokenize(r'"He said \"hi\""');
      expect(tokens.first, const Token(type: 'STRING', value: 'He said "hi"', line: 1, column: 1));
    });

    test('recognizes keywords from config', () {
      final tokens = tokenize(
        'if value == 1',
        const LexerConfig(keywords: ['if', 'else']),
      );
      expect(types(tokens), ['KEYWORD', 'NAME', 'EQUALS_EQUALS', 'NUMBER', 'EOF']);
    });

    test('tracks newlines and columns', () {
      final tokens = tokenize('x = 1\ny = 2');
      expect(tokens[0], const Token(type: 'NAME', value: 'x', line: 1, column: 1));
      expect(tokens[3].type, 'NEWLINE');
      expect(tokens[4], const Token(type: 'NAME', value: 'y', line: 2, column: 1));
    });

    test('throws on unterminated strings and unexpected characters', () {
      expect(() => tokenize('"hello'), throwsA(isA<LexerError>()));
      expect(() => tokenize('@'), throwsA(isA<LexerError>()));
    });

    test('diagnostics are static and never echo caller source', () {
      try {
        tokenize('x @secret');
        fail('Expected LexerError');
      } on LexerError catch (e) {
        expect(e.message, equals(messageUnexpectedCharacter));
        expect(e.errorId, equals(errorIdLexicalError));
        expect((e.line, e.column), equals((1, 3)));
        expect(e.toString().contains('@'), isFalse);
        expect(e.toString().contains('secret'), isFalse);
      }

      try {
        tokenize('"unterminated secret');
        fail('Expected LexerError');
      } on LexerError catch (e) {
        expect(e.message, equals(messageUnterminatedString));
        expect(e.toString().contains('secret'), isFalse);
      }

      try {
        tokenize(r'"dangling\');
        fail('Expected LexerError');
      } on LexerError catch (e) {
        expect(e.message, equals(messageUnterminatedStringBackslash));
      }
    });
  });

  group('tokenizer dfa', () {
    test('classifies characters', () {
      expect(classifyChar(null), 'eof');
      expect(classifyChar('7'), 'digit');
      expect(classifyChar('A'), 'alpha');
      expect(classifyChar('_'), 'underscore');
      expect(classifyChar('+'), 'operator');
      expect(classifyChar('{'), 'open_brace');
      expect(classifyChar('@'), 'other');
    });

    test('dispatches from start to the correct handler states', () {
      final cases = <String, String>{
        'digit': 'in_number',
        'alpha': 'in_name',
        'underscore': 'in_name',
        'quote': 'in_string',
        'newline': 'at_newline',
        'whitespace': 'at_whitespace',
        'operator': 'in_operator',
        'equals': 'in_equals',
        'open_paren': 'in_operator',
        'eof': 'done',
        'other': 'error',
      };

      for (final entry in cases.entries) {
        final dfa = newTokenizerDfa();
        expect(dfa.process(entry.key), entry.value);
      }
    });

    test('is complete and terminal states loop', () {
      final dfa = newTokenizerDfa();
      expect(dfa.isComplete(), isTrue);

      dfa.process('eof');
      expect(dfa.currentState, 'done');
      expect(dfa.process('digit'), 'done');

      final failing = newTokenizerDfa();
      failing.process('other');
      expect(failing.currentState, 'error');
      expect(failing.process('digit'), 'error');
    });
  });

  group('Token value semantics', () {
    test('equality, hashCode and toString cover every field', () {
      const a = Token(type: 'NAME', value: 'x', line: 1, column: 2, flags: 3);
      const b = Token(type: 'NAME', value: 'x', line: 1, column: 2, flags: 3);
      const c = Token(type: 'NAME', value: 'x', line: 1, column: 2);

      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a, isNot(equals(c)));
      expect(a == Object(), isFalse);
      expect(
        a.toString(),
        equals('Token(type: NAME, value: x, line: 1, column: 2, flags: 3)'),
      );
    });
  });
}
