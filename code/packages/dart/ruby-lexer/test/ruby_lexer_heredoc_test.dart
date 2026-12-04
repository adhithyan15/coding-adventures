/// Mirrors of the reference `ruby-lexer` unit suite: heredocs
/// (Phase 3c).
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

import 'test_support.dart';

/// String-token values of [toks], in order.
List<String> strings(List<Token> toks) => [
      for (final t in toks)
        if (t.type == TokenType.string) t.value,
    ];

void main() {
  group('phase 3c heredocs', () {
    test('heredoc simple', () {
      final toks = tokenizeRuby('x = <<EOF\nhello\nworld\nEOF\n');
      expect(
          pairs(toks),
          equals([
            (TokenType.name, 'x'),
            (TokenType.equals, '='),
            (TokenType.string, '<<EOF\nhello\nworld\nEOF'),
            (TokenType.newline, '\n'),
          ]));
    });

    test('heredoc empty body', () {
      final toks = tokenizeRuby('x = <<EOF\nEOF\n');
      expect(strings(toks), equals(['<<EOF\nEOF']));
    });

    test('heredoc single line body', () {
      final toks = tokenizeRuby('x = <<EOF\nhello\nEOF\n');
      expect(strings(toks), equals(['<<EOF\nhello\nEOF']));
    });

    test('heredoc preserves special chars in body', () {
      final toks = tokenizeRuby('x = <<MARKER\nhi #{name} bye\nMARKER\n');
      expect(strings(toks), equals(['<<MARKER\nhi #{name} bye\nMARKER']));
    });

    test('heredoc with keyword shaped tag', () {
      final toks = tokenizeRuby('x = <<END\nbody\nEND\n');
      expect(strings(toks), equals(['<<END\nbody\nEND']));
    });

    test('heredoc lowercase tag', () {
      final toks = tokenizeRuby('x = <<eof\nbody\neof\n');
      expect(strings(toks), equals(['<<eof\nbody\neof']));
    });

    test('heredoc multiple per line fifo', () {
      final toks = tokenizeRuby('x = <<A; y = <<B\nbody-a\nA\nbody-b\nB\n');
      expect(strings(toks), equals(['<<A\nbody-a\nA', '<<B\nbody-b\nB']));
    });

    test('heredoc chained method call keeps postfix tokens', () {
      final toks = tokenizeRuby('x = <<EOF.upcase\nbody\nEOF\n');
      expect(
          pairs(toks),
          equals([
            (TokenType.name, 'x'),
            (TokenType.equals, '='),
            (TokenType.string, '<<EOF\nbody\nEOF'),
            (TokenType.dot, '.'),
            (TokenType.name, 'upcase'),
            (TokenType.newline, '\n'),
          ]));
    });

    test('double left shift is not heredoc after value', () {
      final toks = tokenizeRuby('3 << 1\n');
      expect(
          pairs(toks),
          equals([
            (TokenType.number, '3'),
            (TokenType.name, '<<'),
            (TokenType.number, '1'),
            (TokenType.newline, '\n'),
          ]));
    });

    test('unterminated heredoc records diagnostic', () {
      final (toks, diags) = tokenizeRubyDiag('x = <<EOF\nhello\n');
      expect(strings(toks), equals(['<<EOF\nhello\nEOF']));
      expect(diags.any((d) => d.code == 'unterminated-heredoc'), isTrue);
    });

    test('heredoc after lparen at expression start', () {
      final toks = tokenizeRuby('(<<EOF)\nbody\nEOF\n');
      expect(strings(toks), equals(['<<EOF\nbody\nEOF']));
    });
  });
}
