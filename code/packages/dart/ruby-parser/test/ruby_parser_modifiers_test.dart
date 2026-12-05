/// Mirrors of the reference `ruby-parser` unit suite, part 5:
/// beginless ranges, regex literals, compound assignment, ternaries,
/// and modifier statements.
library;

import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'ruby_parser_test.dart' as p1;
import 'ruby_parser_classes_test.dart' as p2 show treeHasTokenValue;
import 'ruby_parser_expr2_test.dart' as p4 show countValue;

void main() {
  group('phase 10d beginless range', () {
    test('parse beginless range inclusive', () {
      // `x = ..5` — beginless inclusive as an assignment RHS.
      final ast = parseRuby('x = ..5');
      final r = p1.findDescendant(ast, 'range');
      expect(r, isNotNull, reason: 'expected range node');
      expect(p2.treeHasTokenValue(r!, '..'), isTrue,
          reason: 'expected `..` token in the beginless range');
      expect(p1.countChildRule(r, 'logical_or'), equals(1),
          reason: 'beginless range should carry exactly 1 operand');
    });

    test('parse beginless range exclusive', () {
      // `(...5)` — beginless exclusive carries the `...` token.
      final ast = parseRuby('(...5)');
      final r = p1.findDescendant(ast, 'range');
      expect(r, isNotNull, reason: 'expected range node');
      expect(p2.treeHasTokenValue(r!, '...'), isTrue,
          reason: 'expected `...` token in the beginless exclusive range');
    });

    test('parse beginless range parenthesized', () {
      // `(..5)` — parenthesized beginless range.
      final ast = parseRuby('(..5)');
      final r = p1.findDescendant(ast, 'range');
      expect(r, isNotNull, reason: 'expected range node');
      expect(p2.treeHasTokenValue(r!, '..'), isTrue,
          reason: 'expected `..` token in the parenthesized beginless range');
      expect(p1.countChildRule(r, 'logical_or'), equals(1),
          reason: 'beginless range should carry exactly 1 operand');
    });
  });

  group('phase 19a regex literal', () {
    test('parse regex literal', () {
      // `x = /foo/` — assignment RHS is a regex; the `/foo/` lexeme
      // appears verbatim in the tree as a String token.
      final ast = parseRuby('x = /foo/');
      expect(p2.treeHasTokenValue(ast, '/foo/'), isTrue,
          reason: 'expected verbatim `/foo/` regex token in the parse tree');
    });

    test('parse regex literal with flags', () {
      // `x = /foo/i` — flags ride along in the same verbatim lexeme.
      final ast = parseRuby('x = /foo/i');
      expect(p2.treeHasTokenValue(ast, '/foo/i'), isTrue,
          reason: 'expected verbatim `/foo/i` regex token in the parse tree');
    });

    test('parse regex literal in call argument', () {
      // `foo(/bar/)` — regex as a method-call argument.
      final ast = parseRuby('foo(/bar/)');
      expect(p2.treeHasTokenValue(ast, '/bar/'), isTrue,
          reason: 'expected verbatim `/bar/` regex token in the call argument');
    });
  });

  group('phase 19b regex multi flag', () {
    test('parse regex literal multi flag', () {
      // `x = /foo/im` — two trailing flag letters in the lexeme.
      final ast = parseRuby('x = /foo/im');
      expect(p2.treeHasTokenValue(ast, '/foo/im'), isTrue,
          reason: 'expected verbatim `/foo/im` multi-flag regex token');
    });

    test('parse regex literal three flags', () {
      // `x = /a/mix` — three flag letters.
      final ast = parseRuby('x = /a/mix');
      expect(p2.treeHasTokenValue(ast, '/a/mix'), isTrue,
          reason: 'expected verbatim `/a/mix` three-flag regex token');
    });

    test('parse regex literal multi flag in call argument', () {
      // `foo(/bar/im)` — multi-flag regex as a call argument.
      final ast = parseRuby('foo(/bar/im)');
      expect(p2.treeHasTokenValue(ast, '/bar/im'), isTrue,
          reason:
              'expected verbatim `/bar/im` regex token in the call argument');
    });
  });

  group('phase 19c regex interpolation', () {
    test('parse regex literal with interpolation', () {
      // `x = /a#{b}c/` — `#{b}` preserved verbatim in the regex token.
      final ast = parseRuby('x = /a#{b}c/');
      expect(p2.treeHasTokenValue(ast, '/a#{b}c/'), isTrue,
          reason: 'expected verbatim interpolated regex token');
    });

    test('parse regex interpolation single marker', () {
      // `x = /#{b}/` — a lone interpolation marker.
      final ast = parseRuby('x = /#{b}/');
      expect(p2.treeHasTokenValue(ast, '/#{b}/'), isTrue,
          reason: 'expected verbatim regex token');
    });

    test('parse regex interpolation with flags', () {
      // `x = /x#{b}/i` — interpolation plus a trailing flag.
      final ast = parseRuby('x = /x#{b}/i');
      expect(p2.treeHasTokenValue(ast, '/x#{b}/i'), isTrue,
          reason: 'expected verbatim regex token');
    });
  });

  group('phase 19d percent r regex', () {
    test('parse percent r regex literal', () {
      // `x = %r{hello}` — `%r{...}` regex as an assignment RHS.
      final ast = parseRuby('x = %r{hello}');
      expect(p2.treeHasTokenValue(ast, '%r{hello}'), isTrue,
          reason:
              'expected verbatim `%r{hello}` regex token in the parse tree');
    });

    test('parse percent r regex empty', () {
      // `x = %r{}` — empty `%r{}` regex.
      final ast = parseRuby('x = %r{}');
      expect(p2.treeHasTokenValue(ast, '%r{}'), isTrue,
          reason: 'expected verbatim `%r{}` regex token');
    });

    test('parse percent r regex in call argument', () {
      // `foo(%r{bar})` — `%r{...}` regex as a method-call argument.
      final ast = parseRuby('foo(%r{bar})');
      expect(p2.treeHasTokenValue(ast, '%r{bar}'), isTrue,
          reason:
              'expected verbatim `%r{bar}` regex token in the call argument');
    });
  });

  group('phase 6p compound assignment', () {
    test('parse plus equals assignment', () {
      // `x += 1` parses as an assignment with a `+=` operator token.
      final ast = parseRuby('x += 1');
      final assn = p1.findDescendant(ast, 'assignment');
      expect(assn, isNotNull, reason: 'expected assignment');
      expect(p2.treeHasTokenValue(assn!, '+='), isTrue,
          reason: 'expected `+=` token in assignment, got $assn');
    });

    test('parse all arithmetic compound operators', () {
      // Each of `+=`, `-=`, `*=`, `/=` parses as an assignment.
      for (final op in ['+=', '-=', '*=', '/=']) {
        final src = 'x $op 1';
        final ast = parseRuby(src);
        final assn = p1.findDescendant(ast, 'assignment');
        expect(assn, isNotNull, reason: 'expected assignment for `$src`');
        expect(p2.treeHasTokenValue(assn!, op), isTrue,
            reason: 'expected `$op` token in assignment for source `$src`');
      }
    });

    test('parse logical compound operators', () {
      // `||=` and `&&=` are short-circuiting compound assignments.
      for (final op in ['||=', '&&=']) {
        final src = 'x $op 1';
        final ast = parseRuby(src);
        final assn = p1.findDescendant(ast, 'assignment');
        expect(assn, isNotNull, reason: 'expected assignment for `$src`');
        expect(p2.treeHasTokenValue(assn!, op), isTrue,
            reason: 'expected `$op` token in assignment for source `$src`');
      }
    });

    test('parse compound assign with complex rhs', () {
      // The RHS is a full `expression`, so arithmetic flows through.
      final ast = parseRuby('x += 1 + 2');
      final assn = p1.findDescendant(ast, 'assignment');
      expect(assn, isNotNull, reason: 'expected assignment');
      expect(p2.treeHasTokenValue(assn!, '+='), isTrue);
      // Two `+` tokens overall: `treeHasTokenValue` matches by full
      // value; we expect a separate `+` from the RHS sum chain.
      expect(p4.countValue(assn, '+'), equals(1),
          reason: 'expected one bare `+` in the RHS');
      expect(p4.countValue(assn, '+='), equals(1),
          reason: 'expected one `+=` operator');
    });
  });

  group('phase 6o ternary', () {
    test('parse simple ternary', () {
      // `x = 1 ? 2 : 3` — wrapped in an assignment to dodge the
      // bare-NAME-led statement ambiguity (lessons.md).
      final ast = parseRuby('x = 1 ? 2 : 3');
      final t = p1.findDescendant(ast, 'ternary');
      expect(t, isNotNull, reason: 'expected ternary node');
      expect(p2.treeHasTokenValue(t!, '?'), isTrue,
          reason: 'expected `?` token');
      expect(p2.treeHasTokenValue(t, ':'), isTrue,
          reason: 'expected `:` token');
    });

    test('parse ternary right associative', () {
      // `x = a ? b : c ? d : e` — chained ternary,
      // right-associative. Two `?` and two `:` tokens.
      final ast = parseRuby('x = a ? b : c ? d : e');
      final t = p1.findDescendant(ast, 'ternary');
      expect(t, isNotNull, reason: 'expected ternary node');
      expect(p4.countValue(t!, '?'), equals(2),
          reason: 'expected two `?` tokens');
      expect(p4.countValue(t, ':'), equals(2),
          reason: 'expected two `:` tokens');
    });

    test('parse ternary inside array literal', () {
      // `[1 ? 2 : 3]` — ternary as an array element parses cleanly.
      final ast = parseRuby('[1 ? 2 : 3]');
      final arr = p1.findDescendant(ast, 'array_literal');
      expect(arr, isNotNull, reason: 'expected array_literal');
      expect(p1.findDescendant(arr!, 'ternary'), isNotNull,
          reason: 'expected ternary inside array_literal');
      expect(p2.treeHasTokenValue(arr, '?'), isTrue);
      expect(p2.treeHasTokenValue(arr, ':'), isTrue);
    });
  });

  group('phase 6q modifiers', () {
    test('parse if modifier simple', () {
      // `puts "hi" if cond` — paren-less method call + trailing if.
      final ast = parseRuby('puts "hi" if cond');
      final m = p1.findDescendant(ast, 'modifier_statement');
      expect(m, isNotNull, reason: 'expected modifier_statement node');
      expect(p2.treeHasTokenValue(m!, 'if_modifier'), isTrue,
          reason: 'expected `if_modifier` re-tagged keyword');
      // The LHS should be a `method_call_no_paren` child.
      expect(p1.findDescendant(m, 'method_call_no_paren'), isNotNull,
          reason: 'expected method_call_no_paren as LHS');
    });

    test('parse unless modifier with assignment lhs', () {
      // `x = 1 unless cond` — the LHS is an assignment.
      final ast = parseRuby('x = 1 unless cond');
      final m = p1.findDescendant(ast, 'modifier_statement');
      expect(m, isNotNull, reason: 'expected modifier_statement node');
      expect(p2.treeHasTokenValue(m!, 'unless_modifier'), isTrue,
          reason: 'expected `unless_modifier` re-tagged keyword');
      expect(p1.findDescendant(m, 'assignment'), isNotNull,
          reason: 'expected assignment as LHS');
    });

    test('parse while modifier', () {
      // `puts "tick" while cond`.
      final ast = parseRuby('puts "tick" while cond');
      final m = p1.findDescendant(ast, 'modifier_statement');
      expect(m, isNotNull, reason: 'expected modifier_statement node');
      expect(p2.treeHasTokenValue(m!, 'while_modifier'), isTrue,
          reason: 'expected `while_modifier` re-tagged keyword');
    });

    test('parse until modifier with assignment lhs', () {
      // `x = 1 until cond` — until modifier on an assignment.
      final ast = parseRuby('x = 1 until cond');
      final m = p1.findDescendant(ast, 'modifier_statement');
      expect(m, isNotNull, reason: 'expected modifier_statement node');
      expect(p2.treeHasTokenValue(m!, 'until_modifier'), isTrue,
          reason: 'expected `until_modifier` re-tagged keyword');
    });

    test('parse leading if not tagged as modifier', () {
      // Regression: `if y\n  x\nend` is a leading-keyword
      // if_statement, NOT a modifier_statement.
      final ast = parseRuby('if y\n  x = 1\nend');
      expect(p1.findDescendant(ast, 'if_statement'), isNotNull,
          reason: 'expected if_statement (leading keyword form)');
      expect(p1.findDescendant(ast, 'modifier_statement'), isNull,
          reason:
              'must NOT parse leading-keyword `if` as a modifier_statement');
      // And the bare `if` token value must survive (no re-tag).
      expect(p2.treeHasTokenValue(ast, 'if'), isTrue,
          reason: 'leading `if` token value should be untouched');
      expect(p2.treeHasTokenValue(ast, 'if_modifier'), isFalse,
          reason: 'leading `if` must NOT be re-tagged to `if_modifier`');
    });

    test('parse two statements across newline', () {
      // Regression: `x = 1\nif y ... end` is TWO statements
      // (assignment + if_statement), not one modifier_statement.
      final ast = parseRuby('x = 1\nif y\n  z = 2\nend');
      final stmts = p1.countStatements(ast);
      expect(stmts, equals(2),
          reason: 'expected 2 top-level statements, got $stmts');
      expect(p1.findDescendant(ast, 'if_statement'), isNotNull,
          reason: 'second statement should be if_statement');
      expect(p1.findDescendant(ast, 'modifier_statement'), isNull,
          reason: 'must NOT collapse two statements into a modifier_statement');
    });

    test('parse range with paren logical operands', () {
      // `(a || b)..(c || d)` — explicit parens make precedence
      // unambiguous. The range carries `..` and each operand
      // subtree contains its own `||`.
      final ast = parseRuby('(a || b)..(c || d)');
      final r = p1.findDescendant(ast, 'range');
      expect(r, isNotNull, reason: 'expected range node');
      expect(p4.countValue(r!, '..'), equals(1));
      expect(p4.countValue(r, '||'), equals(2),
          reason: 'expected `||` in both operand subtrees');
    });
  });
}
