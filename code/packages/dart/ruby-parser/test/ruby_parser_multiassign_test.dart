/// Mirrors of the reference `ruby-parser` unit suite, part 6:
/// multiple assignment and splats.
library;

import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'ruby_parser_test.dart' as p1;
import 'ruby_parser_classes_test.dart' as p2 show treeHasTokenValue;

int countTokenType(ASTNode node, bool Function(Token t) pred) {
  var n = 0;
  void walk(ASTNode node) {
    for (final c in node.children) {
      if (c is Token && pred(c)) {
        n += 1;
      } else if (c is ASTNode) {
        walk(c);
      }
    }
  }

  walk(node);
  return n;
}

void main() {
  group('phase 6r multi assignment', () {
    test('parse multi assignment two names', () {
      // Smallest form: `a, b = 1, 2`.
      final ast = parseRuby('a, b = 1, 2');
      final m = p1.findDescendant(ast, 'multi_assignment');
      expect(m, isNotNull, reason: 'expected multi_assignment node');
      // The LHS NAME count should be exactly 2; the `EQUALS` token
      // is also part of the multi_assignment node.
      final nameCount = countTokenType(
          m!,
          (t) =>
              t.type == TokenType.name && (t.value == 'a' || t.value == 'b'));
      expect(nameCount, equals(2),
          reason: 'expected 2 LHS NAME tokens for a, b');
      final eqCount = countTokenType(m, (t) => t.type == TokenType.equals);
      expect(eqCount, equals(1), reason: 'expected exactly one `=` token');
    });

    test('parse multi assignment three names', () {
      // Three-LHS form: `a, b, c = 1, 2, 3`.
      final ast = parseRuby('a, b, c = 1, 2, 3');
      final m = p1.findDescendant(ast, 'multi_assignment');
      expect(m, isNotNull, reason: 'expected multi_assignment node for 3-LHS');
      // Three expression subtrees on the RHS.
      expect(p1.countChildRule(m!, 'expression'), equals(3),
          reason: 'expected 3 RHS expression nodes');
    });

    test('parse multi assignment with complex rhs', () {
      // RHS may be any expression — arithmetic, names, etc.
      final ast = parseRuby('a, b = x + 1, y * 2');
      final m = p1.findDescendant(ast, 'multi_assignment');
      expect(m, isNotNull, reason: 'expected multi_assignment node');
      // Each RHS expression carries its own operator.
      expect(p2.treeHasTokenValue(m!, '+'), isTrue,
          reason: 'expected `+` in first RHS');
      expect(p2.treeHasTokenValue(m, '*'), isTrue,
          reason: 'expected `*` in second RHS');
    });
  });

  group('phase 9b splat lhs', () {
    test('parse multi assignment splat at end', () {
      final ast = parseRuby('a, *b = 1, 2, 3');
      final m = p1.findDescendant(ast, 'multi_assignment');
      expect(m, isNotNull, reason: 'expected multi_assignment node');
      // Count mlhs_target children to confirm splat is its own slot.
      expect(p1.countChildRule(m!, 'mlhs_target'), equals(2),
          reason: 'expected 2 mlhs_target nodes');
      expect(p2.treeHasTokenValue(m, '*'), isTrue,
          reason: 'expected `*` in tree');
    });

    test('parse multi assignment splat at start', () {
      final ast = parseRuby('*a, b = 1, 2, 3');
      final m = p1.findDescendant(ast, 'multi_assignment');
      expect(m, isNotNull, reason: 'expected multi_assignment node');
      expect(p1.countChildRule(m!, 'mlhs_target'), equals(2),
          reason: 'expected 2 mlhs_target nodes');
      expect(p2.treeHasTokenValue(m, '*'), isTrue);
    });

    test('parse multi assignment splat in middle', () {
      final ast = parseRuby('a, *b, c = 1, 2, 3, 4');
      final m = p1.findDescendant(ast, 'multi_assignment');
      expect(m, isNotNull, reason: 'expected multi_assignment node');
      expect(p1.countChildRule(m!, 'mlhs_target'), equals(3),
          reason: 'expected 3 mlhs_target nodes');
      expect(p2.treeHasTokenValue(m, '*'), isTrue);
    });
  });

  group('phase 9c single rhs destructure', () {
    test('parse multi assignment single rhs two lhs', () {
      // `a, b = arr` — 2 LHS, 1 RHS, no splat.
      final ast = parseRuby('a, b = arr');
      final m = p1.findDescendant(ast, 'multi_assignment');
      expect(m, isNotNull, reason: 'expected multi_assignment node');
      expect(p1.countChildRule(m!, 'mlhs_target'), equals(2),
          reason: 'expected 2 mlhs_target nodes');
      // No `*` token anywhere — this is the no-splat shape.
      expect(p2.treeHasTokenValue(m, '*'), isFalse,
          reason: 'single-RHS tuple destructure should have no splat');
    });

    test('parse multi assignment single rhs three lhs', () {
      // `a, b, c = arr` — 3 LHS, 1 RHS.
      final ast = parseRuby('a, b, c = arr');
      final m = p1.findDescendant(ast, 'multi_assignment');
      expect(m, isNotNull, reason: 'expected multi_assignment node');
      expect(p1.countChildRule(m!, 'mlhs_target'), equals(3),
          reason: 'expected 3 mlhs_target nodes');
      expect(p2.treeHasTokenValue(m, '*'), isFalse);
    });

    test('parse multi assignment single rhs keeps one rhs expression', () {
      // The grammar should put exactly ONE expression on the RHS for
      // the single-RHS case.
      final ast = parseRuby('a, b = arr');
      final m = p1.findDescendant(ast, 'multi_assignment');
      expect(m, isNotNull, reason: 'expected multi_assignment node');
      // Find the EQUALS token's index, then count expression nodes
      // appearing after it.
      final eqIdx = m!.children.indexWhere((c) => c is Token && c.value == '=');
      expect(eqIdx, isNot(-1),
          reason: 'expected EQUALS token in multi_assignment');
      final rhsExprCount = [
        for (var i = eqIdx + 1; i < m.children.length; i++)
          if (m.children[i] is ASTNode &&
              (m.children[i] as ASTNode).ruleName == 'expression')
            m.children[i],
      ].length;
      expect(rhsExprCount, equals(1),
          reason: 'expected exactly 1 RHS expression, got $rhsExprCount');
    });

    test('parse single assignment not consumed by multi', () {
      // Regression: `a = 1` (one LHS) must still parse as a plain
      // `assignment`, not as a malformed `multi_assignment`.
      final ast = parseRuby('a = 1');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull,
          reason: 'expected `assignment` node for single-LHS form');
      expect(p1.findDescendant(ast, 'multi_assignment'), isNull,
          reason: 'single-LHS must NOT parse as multi_assignment');
    });
  });

  group('phase 6s splats', () {
    test('parse splat param', () {
      // `def f(*args) end` — single splat param.
      final ast = parseRuby('def f(*args)\nend');
      // The `param` subnode is present and carries the `*` token
      // plus the name.
      final param = p1.findDescendant(ast, 'param');
      expect(param, isNotNull, reason: 'expected param subnode');
      expect(p2.treeHasTokenValue(param!, '*'), isTrue,
          reason: 'expected `*` splat prefix');
      expect(p2.treeHasTokenValue(param, 'args'), isTrue,
          reason: 'expected `args` name');
      // Regression: NO `**` prefix.
      expect(p2.treeHasTokenValue(param, '**'), isFalse,
          reason: 'single splat must not produce a `**` token');
    });

    test('parse double splat param', () {
      // `def f(**kwargs) end` — single double-splat param.
      final ast = parseRuby('def f(**kwargs)\nend');
      final param = p1.findDescendant(ast, 'param');
      expect(param, isNotNull, reason: 'expected param subnode');
      expect(p2.treeHasTokenValue(param!, '**'), isTrue,
          reason: 'expected `**` double-splat prefix');
      expect(p2.treeHasTokenValue(param, 'kwargs'), isTrue,
          reason: 'expected `kwargs` name');
    });

    test('parse mixed params with splats', () {
      // `def f(a, *rest, **opts) end` — three params: positional,
      // splat, double-splat.
      final ast = parseRuby('def f(a, *rest, **opts)\nend');
      final paramsNode = p1.findDescendant(ast, 'params');
      expect(paramsNode, isNotNull, reason: 'expected params');
      final paramCount = p1.countChildRule(paramsNode!, 'param');
      expect(paramCount, equals(3),
          reason: 'expected 3 param subnodes, got $paramCount');
      // The whole tree should contain `*`, `**`, and the bare NAMEs.
      expect(p2.treeHasTokenValue(paramsNode, '*'), isTrue);
      expect(p2.treeHasTokenValue(paramsNode, '**'), isTrue);
      expect(p2.treeHasTokenValue(paramsNode, 'rest'), isTrue);
      expect(p2.treeHasTokenValue(paramsNode, 'opts'), isTrue);
    });

    test('parse splat call arg', () {
      // `f(*arr)` — splat call argument.
      final ast = parseRuby('f(*arr)');
      final callArg = p1.findDescendant(ast, 'call_arg');
      expect(callArg, isNotNull, reason: 'expected call_arg subnode');
      expect(p2.treeHasTokenValue(callArg!, '*'), isTrue,
          reason: 'expected `*` in call_arg');
      expect(p2.treeHasTokenValue(callArg, 'arr'), isTrue,
          reason: 'expected `arr` in call_arg');
    });

    test('parse mixed call args with splats', () {
      // `f(1, *arr, **hsh)` — three call_args: positional, splat,
      // double-splat.
      final ast = parseRuby('f(1, *arr, **hsh)');
      final call = p1.findDescendant(ast, 'method_call');
      expect(call, isNotNull, reason: 'expected method_call');
      final argCount = p1.countChildRule(call!, 'call_arg');
      expect(argCount, equals(3),
          reason: 'expected 3 call_args, got $argCount');
      expect(p2.treeHasTokenValue(call, '*'), isTrue);
      expect(p2.treeHasTokenValue(call, '**'), isTrue);
    });

    test('parse double splat only call arg', () {
      // Phase 22a (coverage) — `f(**opts)` with the double-splat as
      // the SOLE argument.
      final ast = parseRuby('f(**opts)');
      final call = p1.findDescendant(ast, 'method_call');
      expect(call, isNotNull, reason: 'expected method_call');
      final argCount = p1.countChildRule(call!, 'call_arg');
      expect(argCount, equals(1),
          reason: 'expected exactly 1 call_arg, got $argCount');
      final callArg = p1.findDescendant(ast, 'call_arg');
      expect(callArg, isNotNull, reason: 'expected call_arg');
      expect(p2.treeHasTokenValue(callArg!, '**'), isTrue,
          reason: 'expected `**` prefix');
      expect(p2.treeHasTokenValue(callArg, 'opts'), isTrue,
          reason: 'expected `opts` name');
    });

    test('parse double splat hash literal inner', () {
      // Phase 22a (coverage) — `f(**{a: 1})`: the double-splat
      // operand is itself a hash literal, not a bare name.
      final ast = parseRuby('f(**{a: 1})');
      final callArg = p1.findDescendant(ast, 'call_arg');
      expect(callArg, isNotNull, reason: 'expected call_arg');
      expect(p2.treeHasTokenValue(callArg!, '**'), isTrue,
          reason: 'expected `**` prefix');
      // The inner hash literal must appear beneath the same call_arg.
      final hash = p1.findDescendant(callArg, 'hash_literal');
      expect(hash, isNotNull,
          reason: 'expected hash_literal inside the double-splat call_arg');
      expect(p2.treeHasTokenValue(hash!, 'a'), isTrue,
          reason: 'expected key `a` in inner hash');
    });
  });
}
