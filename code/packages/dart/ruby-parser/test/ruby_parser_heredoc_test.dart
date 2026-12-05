/// Mirrors of the reference `ruby-parser` unit suite, part 10:
/// heredocs, `defined?`, alias/undef, and magic constants.
library;

import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'ruby_parser_test.dart' as p1;
import 'ruby_parser_classes_test.dart' as p2 show treeHasTokenValue;

void main() {
  group('phase 7b heredoc', () {
    test('parse plain heredoc assignment', () {
      // `x = <<EOF\nhello\nEOF\n` — plain heredoc on RHS.
      final ast = parseRuby('x = <<EOF\nhello\nEOF\n');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull,
          reason: 'expected assignment node');
      expect(p2.treeHasTokenValue(ast, '<<EOF\nhello\nEOF'), isTrue,
          reason: 'expected canonical heredoc lexeme in tree');
    });

    test('parse dash indent heredoc assignment', () {
      // `x = <<-EOF\nhello\n  EOF` — `<<-` indent-tolerant
      // heredoc: closing tag may be indented (lexer Phase 4o).
      final ast = parseRuby('x = <<-EOF\nhello\n  EOF\n');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull);
      // The lexer's canonicalisation strips the indentation from
      // the closing tag in the *value*, so the in-tree lexeme is
      // the canonical form.
      expect(p2.treeHasTokenValue(ast, '<<-EOF\nhello\nEOF'), isTrue,
          reason: 'expected canonical <<- heredoc lexeme in tree');
    });

    test('parse tilde indent heredoc assignment', () {
      // `x = <<~EOF\n  hello\n  EOF` — `<<~` indent-stripping
      // heredoc. The lexer strips common leading indent from each
      // body line before re-wrapping into the canonical token form.
      final ast = parseRuby('x = <<~EOF\n  hello\n  EOF\n');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull);
      // Lexer stripped the common 2-space indent from `  hello`.
      expect(p2.treeHasTokenValue(ast, '<<~EOF\nhello\nEOF'), isTrue,
          reason: 'expected canonical <<~ heredoc with indent stripped');
    });
  });

  group('phase 23b defined', () {
    test('parse defined with parens', () {
      // `x = defined?(y)` — parenthesised operand on an assignment
      // RHS.
      final ast = parseRuby('x = defined?(y)\n');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull,
          reason: 'expected assignment node');
      expect(p1.findDescendant(ast, 'defined_expression'), isNotNull,
          reason: 'expected defined_expression node');
      expect(p2.treeHasTokenValue(ast, 'defined?'), isTrue,
          reason: 'expected the `defined?` keyword token in the tree');
    });

    test('parse defined without parens', () {
      // `x = defined? y` — bare tight form (operand is a NAME
      // factor).
      final ast = parseRuby('x = defined? y\n');
      final d = p1.findDescendant(ast, 'defined_expression');
      expect(d, isNotNull, reason: 'expected defined_expression node');
      // The operand `y` is present as a Name token under the node.
      expect(p2.treeHasTokenValue(d!, 'y'), isTrue,
          reason: 'expected operand `y` under defined_expression');
    });

    test('parse defined statement position', () {
      // `defined?(x)` as a bare expression statement (no
      // assignment).
      final ast = parseRuby('defined?(x)\n');
      expect(p1.findDescendant(ast, 'defined_expression'), isNotNull,
          reason: 'expected defined_expression node in statement position');
    });
  });

  group('phase 24a alias', () {
    test('parse alias basic', () {
      // `alias foo bar` — the canonical two-name form.
      final ast = parseRuby('alias foo bar\n');
      expect(p1.findDescendant(ast, 'alias_statement'), isNotNull,
          reason: 'expected alias_statement node');
      expect(p2.treeHasTokenValue(ast, 'alias'), isTrue,
          reason: 'expected the `alias` keyword token in the tree');
    });

    test('parse alias carries both names', () {
      // Both operands must appear under the alias_statement node.
      final ast = parseRuby('alias size length\n');
      final a = p1.findDescendant(ast, 'alias_statement');
      expect(a, isNotNull, reason: 'expected alias_statement node');
      expect(p2.treeHasTokenValue(a!, 'size'), isTrue,
          reason: 'expected new-name operand `size` under alias_statement');
      expect(p2.treeHasTokenValue(a, 'length'), isTrue,
          reason: 'expected old-name operand `length` under alias_statement');
    });

    test('parse alias not shadowed by method call', () {
      // The leading `alias` keyword must win over the
      // bare-KEYWORD `factor` alternative.
      final ast = parseRuby('alias quux corge\n');
      expect(p1.findDescendant(ast, 'alias_statement'), isNotNull,
          reason: 'expected alias_statement node (alias must not be shadowed)');
      expect(p2.treeHasTokenValue(ast, 'corge'), isTrue,
          reason:
              'expected old-name operand `corge` to be consumed by alias_statement');
    });
  });

  group('phase 24b undef', () {
    test('parse undef basic', () {
      // `undef foo` — the canonical single-name form.
      final ast = parseRuby('undef foo\n');
      expect(p1.findDescendant(ast, 'undef_statement'), isNotNull,
          reason: 'expected undef_statement node');
      expect(p2.treeHasTokenValue(ast, 'undef'), isTrue,
          reason: 'expected the `undef` keyword token in the tree');
    });

    test('parse undef carries name', () {
      // The single operand must appear under the undef_statement
      // node.
      final ast = parseRuby('undef obsolete\n');
      final u = p1.findDescendant(ast, 'undef_statement');
      expect(u, isNotNull, reason: 'expected undef_statement node');
      expect(p2.treeHasTokenValue(u!, 'obsolete'), isTrue,
          reason: 'expected name operand `obsolete` under undef_statement');
    });

    test('parse undef not shadowed by method call', () {
      // The leading `undef` keyword must win over the
      // bare-KEYWORD `factor` alternative.
      final ast = parseRuby('undef quux\n');
      expect(p1.findDescendant(ast, 'undef_statement'), isNotNull,
          reason: 'expected undef_statement node (undef must not be shadowed)');
      expect(p2.treeHasTokenValue(ast, 'quux'), isTrue,
          reason:
              'expected name operand `quux` to be consumed by undef_statement');
    });
  });

  group('magic constants', () {
    test('parse file keyword as factor', () {
      // Phase 23a (FC) — `__FILE__` is NOT a lexer keyword (it
      // starts with `_`, so it lexes as an ordinary NAME) and needs
      // no grammar rule: it parses through `factor`'s bare-NAME
      // alternative.
      final ast = parseRuby('__FILE__\n');
      expect(p2.treeHasTokenValue(ast, '__FILE__'), isTrue,
          reason: 'expected `__FILE__` token to be present in the parse tree');
    });

    test('parse file keyword in call arg', () {
      // `puts(__FILE__)` — `__FILE__` parses as a call argument
      // expression (factor → NAME).
      final ast = parseRuby('puts(__FILE__)\n');
      expect(p2.treeHasTokenValue(ast, '__FILE__'), isTrue,
          reason:
              'expected `__FILE__` token in the `puts(__FILE__)` call args');
    });

    test('parse file keyword in assignment rhs', () {
      // `path = __FILE__` — `__FILE__` parses as the assignment
      // RHS expression.
      final ast = parseRuby('path = __FILE__\n');
      expect(p2.treeHasTokenValue(ast, 'path'), isTrue,
          reason: 'expected LHS name `path` in the assignment');
      expect(p2.treeHasTokenValue(ast, '__FILE__'), isTrue,
          reason: 'expected `__FILE__` token as the assignment RHS');
    });

    test('parse line keyword as factor', () {
      // Phase 23c (FC) — `__LINE__`, like `__FILE__`, is NOT a
      // lexer keyword and needs no grammar rule.
      final ast = parseRuby('__LINE__\n');
      expect(p2.treeHasTokenValue(ast, '__LINE__'), isTrue,
          reason: 'expected `__LINE__` token to be present in the parse tree');
    });

    test('parse line keyword in call arg', () {
      // `puts(__LINE__)` — `__LINE__` parses as a call argument
      // expression (factor → NAME).
      final ast = parseRuby('puts(__LINE__)\n');
      expect(p2.treeHasTokenValue(ast, '__LINE__'), isTrue,
          reason:
              'expected `__LINE__` token in the `puts(__LINE__)` call args');
    });

    test('parse line keyword in assignment rhs', () {
      // `n = __LINE__` — `__LINE__` parses as the assignment RHS
      // expression.
      final ast = parseRuby('n = __LINE__\n');
      expect(p2.treeHasTokenValue(ast, 'n'), isTrue,
          reason: 'expected LHS name `n` in the assignment');
      expect(p2.treeHasTokenValue(ast, '__LINE__'), isTrue,
          reason: 'expected `__LINE__` token as the assignment RHS');
    });

    test('parse dir keyword as factor', () {
      // Phase 23d (FC) — `__dir__`, like `__FILE__` / `__LINE__`,
      // is NOT a lexer keyword (it lexes as an ordinary NAME) and
      // needs no grammar rule.
      final ast = parseRuby('__dir__\n');
      expect(p2.treeHasTokenValue(ast, '__dir__'), isTrue,
          reason: 'expected `__dir__` token to be present in the parse tree');
    });
  });
}
