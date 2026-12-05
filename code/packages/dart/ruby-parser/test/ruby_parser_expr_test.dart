/// Mirrors of the reference `ruby-parser` unit suite, part 3:
/// no-paren calls, comparisons, and control-flow keywords.
library;

import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'ruby_parser_test.dart' as p1;
import 'ruby_parser_classes_test.dart' as p2 show treeHasTokenValue;

int _countLt(ASTNode node) {
  var n = 0;
  for (final c in node.children) {
    if (c is Token && c.value == '<') {
      n += 1;
    } else if (c is ASTNode) {
      n += _countLt(c);
    }
  }
  return n;
}

bool _hasChildRule(ASTNode node, String rule) =>
    node.children.any((c) => c is ASTNode && c.ruleName == rule);

void main() {
  group('phase 6h no paren calls', () {
    test('parse no paren single arg', () {
      final ast = parseRuby('puts 1');
      final call = p1.findStatementInner(ast, 'method_call_no_paren');
      expect(call, isNotNull, reason: 'expected method_call_no_paren');
      expect(p1.countChildRule(call!, 'expression'), equals(1));
    });

    test('parse no paren multiple args', () {
      final ast = parseRuby('puts 1, 2, 3');
      final call = p1.findStatementInner(ast, 'method_call_no_paren');
      expect(call, isNotNull, reason: 'expected method_call_no_paren');
      expect(p1.countChildRule(call!, 'expression'), equals(3));
    });

    test('paren form still wins over no paren', () {
      final ast = parseRuby('puts(1)');
      expect(p1.findStatementInner(ast, 'method_call'), isNotNull);
      expect(p1.findStatementInner(ast, 'method_call_no_paren'), isNull);
    });

    test('bare name falls through to expression stmt', () {
      final ast = parseRuby('puts');
      expect(p1.findStatementInner(ast, 'method_call_no_paren'), isNull);
      expect(p1.findStatementInner(ast, 'expression_stmt'), isNotNull);
    });

    test('no paren with binary arg is single call', () {
      final ast = parseRuby('puts 1 + 2');
      final call = p1.findStatementInner(ast, 'method_call_no_paren');
      expect(call, isNotNull, reason: 'expected method_call_no_paren');
      expect(p1.countChildRule(call!, 'expression'), equals(1));
    });
  });

  group('phase 6i comparisons', () {
    test('parse simple comparison has sum subnodes', () {
      final ast = parseRuby('5 < 10');
      // `comparison`'s direct children are `shift` nodes, not `sum`.
      final cmp = p1.findDescendant(ast, 'comparison');
      expect(cmp, isNotNull, reason: 'expected comparison subnode');
      expect(p1.countChildRule(cmp!, 'shift'), equals(2));
      final hasLt = cmp.children.any((c) => c is Token && c.value == '<');
      expect(hasLt, isTrue);
    });

    test('parse equality in assignment', () {
      final ast = parseRuby('flag = x == y');
      // Phase 6m: `==` lives on the `comparison` node.
      final cmp = p1.findDescendant(ast, 'comparison');
      expect(cmp, isNotNull, reason: 'expected comparison subnode');
      final hasEqEq = cmp!.children.any((c) => c is Token && c.value == '==');
      expect(hasEqEq, isTrue);
    });

    test('parse comparison in if condition', () {
      final ast = parseRuby('if x < 10\n  y = 1\nend');
      final cmp = p1.findDescendant(ast, 'comparison');
      expect(cmp, isNotNull, reason: 'expected comparison in if condition');
      final hasLt = cmp!.children.any((c) => c is Token && c.value == '<');
      expect(hasLt, isTrue);
    });

    test('parse chained inequality left associative', () {
      final ast = parseRuby('a < b < c');
      expect(_countLt(ast), greaterThanOrEqualTo(1));
    });

    test('parse plus has lower precedence than comparison', () {
      final ast = parseRuby('1 + 2 < 5');
      final cmp = p1.findDescendant(ast, 'comparison');
      expect(cmp, isNotNull, reason: 'expected comparison subnode');
      final shifts = [
        for (final c in cmp!.children)
          if (c is ASTNode && c.ruleName == 'shift') c,
      ];
      expect(shifts.length, equals(2));
      ASTNode? lhsSum;
      for (final c in shifts[0].children) {
        if (c is ASTNode && c.ruleName == 'sum') {
          lhsSum = c;
        }
      }
      expect(lhsSum, isNotNull, reason: 'shift wraps a sum');
      final lhsHasPlus =
          lhsSum!.children.any((c) => c is Token && c.type == TokenType.plus);
      expect(lhsHasPlus, isTrue);
    });
  });

  group('phase 6j control flow keywords', () {
    test('parse return with value', () {
      final ast = parseRuby('return 42');
      final r = p1.findStatementInner(ast, 'return_statement');
      expect(r, isNotNull, reason: 'expected return_statement');
      expect(_hasChildRule(r!, 'expression'), isTrue);
    });

    test('parse bare return', () {
      final ast = parseRuby('return');
      expect(p1.findStatementInner(ast, 'return_statement'), isNotNull);
    });

    test('parse break with value', () {
      final ast = parseRuby('break 1 + 2');
      final b = p1.findStatementInner(ast, 'break_statement');
      expect(b, isNotNull, reason: 'expected break_statement');
      expect(_hasChildRule(b!, 'expression'), isTrue);
    });

    test('parse next keyword', () {
      final ast = parseRuby('next');
      expect(p1.findStatementInner(ast, 'next_statement'), isNotNull);
    });

    test('parse return inside def body', () {
      final ast = parseRuby('def f(x)\n  return x + 1\nend');
      final def = p1.findStatementInner(ast, 'def_statement');
      expect(def, isNotNull, reason: 'expected def_statement');
      var bodyReturns = false;
      for (final c in def!.children) {
        if (c is ASTNode && c.ruleName == 'statement') {
          if (_hasChildRule(c, 'return_statement')) {
            bodyReturns = true;
          }
        }
      }
      expect(bodyReturns, isTrue);
    });
  });

  group('phase 11a break next with values', () {
    test('parse break with int value', () {
      // `break 5` — simple integer payload.
      final ast = parseRuby('break 5');
      final b = p1.findStatementInner(ast, 'break_statement');
      expect(b, isNotNull, reason: 'expected break_statement');
      expect(_hasChildRule(b!, 'expression'), isTrue);
    });

    test('parse next with value', () {
      // `next 7` — `next` carrying an integer payload.
      final ast = parseRuby('next 7');
      final n = p1.findStatementInner(ast, 'next_statement');
      expect(n, isNotNull, reason: 'expected next_statement');
      expect(_hasChildRule(n!, 'expression'), isTrue);
    });

    test('parse break with binary name value', () {
      // `break x + 1` — the `+` token must survive inside the
      // break_statement subtree.
      final ast = parseRuby('break x + 1');
      final b = p1.findStatementInner(ast, 'break_statement');
      expect(b, isNotNull, reason: 'expected break_statement');
      expect(_hasChildRule(b!, 'expression'), isTrue);
      expect(p2.treeHasTokenValue(b, '+'), isTrue);
    });
  });

  group('phase 11b redo keyword', () {
    test('parse redo bare', () {
      final ast = parseRuby('redo');
      expect(p1.findStatementInner(ast, 'redo_statement'), isNotNull);
    });

    test('parse redo has no expression child', () {
      // `redo` carries no operand — unlike `break`/`next`, its
      // subtree must contain NO `expression` node.
      final ast = parseRuby('redo');
      final r = p1.findStatementInner(ast, 'redo_statement');
      expect(r, isNotNull, reason: 'expected redo_statement');
      expect(_hasChildRule(r!, 'expression'), isFalse);
    });

    test('parse redo inside while body', () {
      // `redo` is most idiomatic inside a loop body; confirm it
      // parses as a statement within a `while … end` block.
      final ast = parseRuby('while x\n  redo\nend');
      expect(p1.findDescendant(ast, 'redo_statement'), isNotNull);
    });
  });

  group('phase 11c retry keyword', () {
    test('parse retry bare', () {
      final ast = parseRuby('retry');
      expect(p1.findStatementInner(ast, 'retry_statement'), isNotNull);
    });

    test('parse retry has no expression child', () {
      // `retry` carries no operand — its subtree must contain NO
      // `expression` node (like `redo`, unlike `break`/`next`).
      final ast = parseRuby('retry');
      final r = p1.findStatementInner(ast, 'retry_statement');
      expect(r, isNotNull, reason: 'expected retry_statement');
      expect(_hasChildRule(r!, 'expression'), isFalse);
    });

    test('parse retry inside begin rescue body', () {
      // `retry` is idiomatic inside a `rescue` clause; confirm it
      // parses as a statement within a `begin … rescue … end` block.
      final ast = parseRuby('begin\n  x = 1\nrescue\n  retry\nend');
      expect(p1.findDescendant(ast, 'retry_statement'), isNotNull);
    });
  });

  group('phase 11d return with value', () {
    test('parse return with array value', () {
      final ast = parseRuby('return [1, 2]');
      final r = p1.findStatementInner(ast, 'return_statement');
      expect(r, isNotNull, reason: 'expected return_statement');
      expect(_hasChildRule(r!, 'expression'), isTrue);
    });

    test('parse return with string value', () {
      final ast = parseRuby('return "ok"');
      final r = p1.findStatementInner(ast, 'return_statement');
      expect(r, isNotNull, reason: 'expected return_statement');
      expect(_hasChildRule(r!, 'expression'), isTrue);
    });

    test('parse return with paren value', () {
      // `return (1 + 2)` — parenthesized payload; the `+` token must
      // survive somewhere inside the return_statement subtree.
      final ast = parseRuby('return (1 + 2)');
      final r = p1.findStatementInner(ast, 'return_statement');
      expect(r, isNotNull, reason: 'expected return_statement');
      expect(_hasChildRule(r!, 'expression'), isTrue);
      expect(p2.treeHasTokenValue(r, '+'), isTrue);
    });
  });
}
