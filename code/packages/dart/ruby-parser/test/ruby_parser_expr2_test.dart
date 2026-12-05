/// Mirrors of the reference `ruby-parser` unit suite, part 4:
/// unary minus, receiver chains, logical operators, ranges.
library;

import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'ruby_parser_test.dart' as p1;
import 'ruby_parser_classes_test.dart' as p2 show treeHasTokenValue;

int countDescendants(ASTNode ast, String rule) {
  var n = ast.ruleName == rule ? 1 : 0;
  for (final c in ast.children) {
    if (c is ASTNode) {
      n += countDescendants(c, rule);
    }
  }
  return n;
}

int countValue(ASTNode node, String val) {
  var n = 0;
  for (final c in node.children) {
    if (c is Token && c.value == val) {
      n += 1;
    } else if (c is ASTNode) {
      n += countValue(c, val);
    }
  }
  return n;
}

bool hasPlus(ASTNode node) {
  for (final c in node.children) {
    if (c is Token) {
      if (c.type == TokenType.plus) {
        return true;
      }
    } else if (c is ASTNode) {
      if (hasPlus(c)) {
        return true;
      }
    }
  }
  return false;
}

void main() {
  group('phase 6k unary minus', () {
    test('parse unary minus on number', () {
      final ast = parseRuby('x = -5');
      expect(p1.findDescendant(ast, 'unary_minus'), isNotNull);
    });

    test('parse unary minus on name', () {
      final ast = parseRuby('x = -y');
      final um = p1.findDescendant(ast, 'unary_minus');
      expect(um, isNotNull, reason: 'expected unary_minus');
      String? nameTok;
      for (final c in um!.children) {
        if (c is ASTNode && c.ruleName == 'factor') {
          for (final cc in c.children) {
            if (cc is Token && cc.type == TokenType.name) {
              nameTok = cc.value;
            }
          }
        }
      }
      expect(nameTok, equals('y'));
    });

    test('parse unary minus on parenthesised expression', () {
      final ast = parseRuby('x = -(1 + 2)');
      expect(p1.findDescendant(ast, 'unary_minus'), isNotNull);
    });

    test('parse double unary minus nests', () {
      final ast = parseRuby('x = --5');
      final outer = p1.findDescendant(ast, 'unary_minus');
      expect(outer, isNotNull, reason: 'expected outer unary_minus');
      expect(p1.findDescendant(outer!, 'unary_minus'), isNotNull);
    });

    test('parse unary minus with binary addition', () {
      final ast = parseRuby('x = -5 + 3');
      expect(p1.findDescendant(ast, 'unary_minus'), isNotNull);
      // The expression also contains a PLUS somewhere in its tree.
      expect(hasPlus(ast), isTrue);
    });
  });

  group('phase 6l receiver chains', () {
    test('parse single dot call', () {
      // `foo.bar` — one dot_call. Lives inside a `factor` because
      // it's an expression-position chain (no head call).
      final ast = parseRuby('foo.bar');
      final dotCalls = countDescendants(ast, 'dot_call');
      expect(dotCalls, equals(1),
          reason: 'expected exactly 1 dot_call, got $dotCalls');
    });

    test('parse chained dot calls', () {
      // `foo.bar.baz` — two dot_calls in sequence under the same
      // factor. Left-to-right chain: `(foo.bar).baz`.
      final ast = parseRuby('foo.bar.baz');
      final dotCalls = countDescendants(ast, 'dot_call');
      expect(dotCalls, equals(2),
          reason: 'expected exactly 2 dot_calls, got $dotCalls');
    });

    test('parse method call with dot chain', () {
      // `foo(1).bar` — head is a method_call, tail is one dot_call
      // appended to it.
      final ast = parseRuby('foo(1).bar');
      final dotCalls = countDescendants(ast, 'dot_call');
      expect(dotCalls, equals(1),
          reason: 'expected exactly 1 dot_call, got $dotCalls');
      // And the method_call rule fired (head call).
      expect(p1.findDescendant(ast, 'method_call'), isNotNull);
    });

    test('parse dot call with args', () {
      // `foo.bar(1, 2)` — dot_call's optional arg list is populated.
      final ast = parseRuby('foo.bar(1, 2)');
      final dot = p1.findDescendant(ast, 'dot_call');
      expect(dot, isNotNull, reason: 'dot_call expected');
      // Phase 6s: each argument is wrapped in a `call_arg` rule.
      final argCount = p1.countChildRule(dot!, 'call_arg');
      expect(argCount, equals(2),
          reason: 'expected 2 dot_call args, got $argCount');
    });

    test('parse chain inside assignment rhs', () {
      // `x = a.b.c` — chain in expression position parses inside
      // the RHS of an assignment.
      final ast = parseRuby('x = a.b.c');
      final dotCalls = countDescendants(ast, 'dot_call');
      expect(dotCalls, equals(2),
          reason: 'expected 2 dot_calls, got $dotCalls');
    });
  });

  group('phase 6m logical operators', () {
    test('parse logical or symbol form', () {
      // `a || b` — the parse tree contains a `logical_or` node and
      // a `||` token.
      final ast = parseRuby('a || b');
      expect(p1.findDescendant(ast, 'logical_or'), isNotNull,
          reason: 'expected logical_or rule node in tree');
      expect(p2.treeHasTokenValue(ast, '||'), isTrue,
          reason: 'expected `||` token in tree');
    });

    test('parse logical and symbol form', () {
      final ast = parseRuby('a && b');
      expect(p1.findDescendant(ast, 'logical_and'), isNotNull,
          reason: 'expected logical_and rule node in tree');
      expect(p2.treeHasTokenValue(ast, '&&'), isTrue,
          reason: 'expected `&&` token in tree');
    });

    test('parse logical keyword form', () {
      // `a or b` — keyword form lowers through logical_or too.
      final ast = parseRuby('a or b');
      expect(p1.findDescendant(ast, 'logical_or'), isNotNull,
          reason: 'expected logical_or rule node in tree');
      expect(p2.treeHasTokenValue(ast, 'or'), isTrue,
          reason: 'expected `or` keyword token in tree');
    });

    test('parse logical not prefix', () {
      // `!x` and `not x` both produce a `logical_not` with a
      // `!` or `not` leading token.
      final ast = parseRuby('!x');
      final lnot = p1.findDescendant(ast, 'logical_not');
      expect(lnot, isNotNull, reason: 'expected logical_not');
      final hasBang = lnot!.children.any((c) => c is Token && c.value == '!');
      expect(hasBang, isTrue, reason: 'expected `!` token under logical_not');
    });

    test('parse logical chain and then or precedence', () {
      // `a && b || c` — `&&` binds tighter than `||`, so this
      // parses as `(a && b) || c`.
      final ast = parseRuby('a && b || c');
      // There should be exactly one `||` and one `&&` token.
      expect(countValue(ast, '||'), equals(1));
      expect(countValue(ast, '&&'), equals(1));
    });

    test('parse logical or inside def body', () {
      // Sanity check that `||` inside a def body parses as a
      // def_statement (and not as some misparse that swallows the
      // `def`). See the reference comment for the v0-framework
      // limitation this works around with parens.
      final ast = parseRuby('def myor(a, b)\n  (a || b)\nend\n');
      expect(p1.findDescendant(ast, 'def_statement'), isNotNull,
          reason: 'expected def_statement to be present');
      expect(p1.findDescendant(ast, 'logical_or'), isNotNull,
          reason: 'expected logical_or inside def body');
    });
  });

  group('phase 6n ranges', () {
    test('parse inclusive range', () {
      // `1..5` — a `range` node with two `logical_or` operand
      // children and a `..` token between them.
      final ast = parseRuby('1..5');
      final r = p1.findDescendant(ast, 'range');
      expect(r, isNotNull, reason: 'expected range node');
      expect(p2.treeHasTokenValue(r!, '..'), isTrue,
          reason: 'expected `..` token inside the range node');
      // Two logical_or operands flank the `..`.
      expect(p1.countChildRule(r, 'logical_or'), equals(2),
          reason: 'expected 2 logical_or operands');
    });

    test('parse exclusive range', () {
      // `1...5` — same shape as inclusive but `...` token.
      final ast = parseRuby('1...5');
      final r = p1.findDescendant(ast, 'range');
      expect(r, isNotNull, reason: 'expected range node');
      expect(p2.treeHasTokenValue(r!, '...'), isTrue,
          reason: 'expected `...` token inside the range node');
    });

    test('parse range in assignment rhs', () {
      // `x = 1..10` — range expression nests inside an assignment.
      final ast = parseRuby('x = 1..10');
      // The assignment rule still fires.
      expect(p1.findDescendant(ast, 'assignment'), isNotNull);
      // And there's a range node somewhere below.
      final r = p1.findDescendant(ast, 'range');
      expect(r, isNotNull, reason: 'expected range node');
      expect(p2.treeHasTokenValue(r!, '..'), isTrue);
    });

    test('parse range with arithmetic endpoints', () {
      // `1 + 2 .. 10 - 3` — both endpoints are arithmetic. Range
      // binds looser than `+`/`-`, so this parses as
      // `(1 + 2) .. (10 - 3)`.
      final ast = parseRuby('1 + 2 .. 10 - 3');
      final r = p1.findDescendant(ast, 'range');
      expect(r, isNotNull, reason: 'expected range node');
      // The range carries exactly one `..` token and the two
      // arithmetic operator tokens (`+`, `-`) live inside its
      // operand subtrees.
      expect(countValue(r!, '..'), equals(1),
          reason: 'expected exactly one `..` token');
      expect(countValue(r, '+'), equals(1),
          reason: 'expected `+` inside the range');
      expect(countValue(r, '-'), equals(1),
          reason: 'expected `-` inside the range');
    });

    test('parse range inside array literal', () {
      // `[1..5]` — range expression as an array element.
      final ast = parseRuby('[1..5]');
      final arr = p1.findDescendant(ast, 'array_literal');
      expect(arr, isNotNull, reason: 'expected array_literal');
      // Range nested inside the array.
      expect(p1.findDescendant(arr!, 'range'), isNotNull,
          reason: 'expected range inside array_literal');
      expect(p2.treeHasTokenValue(arr, '..'), isTrue);
    });
  });

  group('phase 10a inclusive range positions', () {
    test('parse inclusive range string endpoints', () {
      // `"a".."z"` — string literal endpoints.
      final ast = parseRuby('"a".."z"');
      final r = p1.findDescendant(ast, 'range');
      expect(r, isNotNull, reason: 'expected range node');
      expect(p2.treeHasTokenValue(r!, '..'), isTrue,
          reason: 'expected `..` token inside the string-endpoint range');
      expect(p1.countChildRule(r, 'logical_or'), equals(2),
          reason: 'expected 2 logical_or operands');
    });

    test('parse inclusive range as call argument', () {
      // `foo(1..5)` — an inclusive range used as a method-call
      // argument. The range node must appear below the call's
      // argument list.
      final ast = parseRuby('foo(1..5)');
      final r = p1.findDescendant(ast, 'range');
      expect(r, isNotNull, reason: 'expected range node');
      expect(p2.treeHasTokenValue(r!, '..'), isTrue,
          reason: 'expected `..` token in the call-argument range');
    });

    test('parse inclusive range parenthesized', () {
      // `(1..5)` — a parenthesized inclusive range.
      final ast = parseRuby('(1..5)');
      final r = p1.findDescendant(ast, 'range');
      expect(r, isNotNull, reason: 'expected range node');
      expect(p2.treeHasTokenValue(r!, '..'), isTrue,
          reason: 'expected `..` token in the parenthesized range');
    });
  });

  group('phase 10c endless range', () {
    test('parse endless range inclusive', () {
      // `1..` — endless inclusive range: one operand, `..` token,
      // no trailing operand.
      final ast = parseRuby('1..');
      final r = p1.findDescendant(ast, 'range');
      expect(r, isNotNull, reason: 'expected range node');
      expect(p2.treeHasTokenValue(r!, '..'), isTrue,
          reason: 'expected `..` token in the endless range');
      expect(p1.countChildRule(r, 'logical_or'), equals(1),
          reason: 'endless range should carry exactly 1 operand');
    });

    test('parse endless range exclusive', () {
      // `1...` — endless exclusive range carries the `...` token.
      final ast = parseRuby('1...');
      final r = p1.findDescendant(ast, 'range');
      expect(r, isNotNull, reason: 'expected range node');
      expect(p2.treeHasTokenValue(r!, '...'), isTrue,
          reason: 'expected `...` token in the endless exclusive range');
      expect(p1.countChildRule(r, 'logical_or'), equals(1),
          reason: 'endless range should carry exactly 1 operand');
    });

    test('parse endless range parenthesized', () {
      // `(1..)` — the closer here is `)`; the optional operand
      // matches nothing and the range stays endless.
      final ast = parseRuby('(1..)');
      final r = p1.findDescendant(ast, 'range');
      expect(r, isNotNull, reason: 'expected range node');
      expect(p2.treeHasTokenValue(r!, '..'), isTrue,
          reason: 'expected `..` token in the parenthesized endless range');
      expect(p1.countChildRule(r, 'logical_or'), equals(1),
          reason: 'endless range should carry exactly 1 operand');
    });
  });
}
