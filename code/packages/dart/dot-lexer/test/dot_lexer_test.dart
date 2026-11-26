/// Mirror of the reference crate's test module.
library;

import 'package:coding_adventures_dot_lexer/dot_lexer.dart';
import 'package:test/test.dart';

List<DotTokenKind> kinds(String src) =>
    [for (final t in tokenise(src).tokens) t.kind];

void main() {
  group('reference', () {
    test('version_exists', () {
      expect(dotLexerVersion, '0.1.0');
    });

    test('empty_input_produces_eof', () {
      final r = tokenise('');
      expect(r.tokens.length, 1);
      expect(r.tokens[0].kind, DotTokenKind.eof);
      expect(r.errors, isEmpty);
    });

    test('keywords_are_recognised', () {
      expect(
        kinds('strict graph digraph node edge subgraph'),
        [
          DotTokenKind.strict,
          DotTokenKind.graph,
          DotTokenKind.digraph,
          DotTokenKind.node,
          DotTokenKind.edge,
          DotTokenKind.subgraph,
          DotTokenKind.eof,
        ],
      );
    });

    test('keywords_are_case_insensitive', () {
      expect(kinds('DIGRAPH'), [DotTokenKind.digraph, DotTokenKind.eof]);
      expect(kinds('Graph'), [DotTokenKind.graph, DotTokenKind.eof]);
      expect(kinds('STRICT'), [DotTokenKind.strict, DotTokenKind.eof]);
    });

    test('punctuation_tokens', () {
      expect(
        kinds('{}[]=;,:'),
        [
          DotTokenKind.lBrace,
          DotTokenKind.rBrace,
          DotTokenKind.lBracket,
          DotTokenKind.rBracket,
          DotTokenKind.equals,
          DotTokenKind.semicolon,
          DotTokenKind.comma,
          DotTokenKind.colon,
          DotTokenKind.eof,
        ],
      );
    });

    test('directed_edge_arrow', () {
      expect(kinds('->'), [DotTokenKind.arrow, DotTokenKind.eof]);
    });

    test('undirected_edge_dashdash', () {
      expect(kinds('--'), [DotTokenKind.dashDash, DotTokenKind.eof]);
    });

    test('unquoted_identifiers', () {
      final r = tokenise('foo _bar A1');
      expect(r.tokens[0].kind, DotTokenKind.id);
      expect(r.tokens[0].value, 'foo');
      expect(r.tokens[1].value, '_bar');
      expect(r.tokens[2].value, 'A1');
    });

    test('numerals', () {
      final r = tokenise('3.14 -42 .5 0');
      expect(r.tokens[0].value, '3.14');
      expect(r.tokens[1].value, '-42');
      expect(r.tokens[2].value, '.5');
      expect(r.tokens[3].value, '0');
    });

    test('quoted_string', () {
      final r = tokenise('"hello world"');
      expect(r.tokens[0].kind, DotTokenKind.id);
      expect(r.tokens[0].value, 'hello world');
    });

    test('quoted_string_with_escapes', () {
      final r = tokenise(r'"say \"hi\""');
      expect(r.tokens[0].value, 'say "hi"');
    });

    test('html_string', () {
      // DOT HTML labels use double angle brackets: the outer <> delimit the
      // DOT string, and the inner <b>...</b> is the HTML content.
      // Balanced nesting: <<b>text</b>> has depth 1→2→1→2→1→0.
      final r = tokenise('<<b>text</b>>');
      expect(r.tokens[0].kind, DotTokenKind.id);
      expect(r.tokens[0].value, '<b>text</b>');
    });

    test('line_comment_is_skipped', () {
      final r = tokenise('// this is a comment\ndigraph');
      expect(r.tokens[0].kind, DotTokenKind.digraph);
    });

    test('block_comment_is_skipped', () {
      final r = tokenise('/* open */ digraph /* close */');
      expect(r.tokens[0].kind, DotTokenKind.digraph);
      expect(r.tokens[1].kind, DotTokenKind.eof);
    });

    test('line_numbers_increment_at_newlines', () {
      final r = tokenise('a\nb\nc');
      expect(r.tokens[0].line, 1);
      expect(r.tokens[1].line, 2);
      expect(r.tokens[2].line, 3);
    });

    test('small_digraph', () {
      final r = tokenise('digraph G { A -> B }');
      expect(r.errors, isEmpty);
      expect(
        [for (final t in r.tokens) t.kind],
        [
          DotTokenKind.digraph,
          DotTokenKind.id, // G
          DotTokenKind.lBrace,
          DotTokenKind.id, // A
          DotTokenKind.arrow,
          DotTokenKind.id, // B
          DotTokenKind.rBrace,
          DotTokenKind.eof,
        ],
      );
      final v = [for (final t in r.tokens) t.value];
      expect(v[1], 'G');
      expect(v[3], 'A');
      expect(v[5], 'B');
    });

    test('attributes_parse', () {
      final r = tokenise('digraph { A [label="hello", shape=box] }');
      expect(r.errors, isEmpty);
      // Check the label value was unquoted
      final labelTok = r.tokens.firstWhere((t) => t.value == 'hello');
      expect(labelTok.kind, DotTokenKind.id);
    });

    test('unknown_character_produces_error', () {
      final r = tokenise('digraph { @ }');
      expect(r.errors.length, 1);
      expect(r.errors[0].message, contains('unexpected character'));
      // Tokens before and after the bad char are still present.
      expect(r.tokens.any((t) => t.kind == DotTokenKind.digraph), isTrue);
    });

    test('coverage_string_escape_arms', () {
      var r = tokenise(r'"a\\b"');
      expect(r.tokens[0].value, r'a\b');
      r = tokenise(r'"a\nb"');
      expect(r.tokens[0].value, 'a\nb');
      r = tokenise(r'"a\tb"');
      expect(r.tokens[0].value, 'a\tb');
      // Unknown escapes pass through with the backslash kept.
      r = tokenise(r'"a\qb"');
      expect(r.tokens[0].value, r'a\qb');
      // A backslash at end of input errors.
      r = tokenise('"abc\\');
      expect(r.errors.length, 1);
      expect(r.errors[0].message,
          contains('unexpected end of input in string escape'));
    });

    test('coverage_value_equality', () {
      const a = DotToken(kind: DotTokenKind.id, value: 'x', line: 1, col: 1);
      const b = DotToken(kind: DotTokenKind.id, value: 'x', line: 1, col: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('DotToken'));
      expect(a == 'x', isFalse);
      const e1 = DotLexError(message: 'm', line: 1, col: 2);
      const e2 = DotLexError(message: 'm', line: 1, col: 2);
      expect(e1, e2);
      expect(e1.hashCode, e2.hashCode);
      expect(e1.toString(), contains('DotLexError'));
      expect(e1 == 'm', isFalse);
      expect(
        const DotToken(kind: DotTokenKind.id, value: 'x', line: 1, col: 1),
        isNot(
            const DotToken(kind: DotTokenKind.id, value: 'y', line: 1, col: 1)),
      );
    });
  });
}
