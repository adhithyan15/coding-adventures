/// Mirrors of the reference `ruby-parser` unit suite, part 12:
/// rightward assignment, hash shorthand, operator assignment.
library;

import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'ruby_parser_test.dart' as p1;
import 'ruby_parser_classes_test.dart' as p2 show treeHasTokenValue;

List<ASTNode> childStatements(ASTNode ast) => [
      for (final c in ast.children)
        if (c is ASTNode && c.ruleName == 'statement') c,
    ];

void main() {
  group('phase 7e rightward', () {
    test('parse rightward assignment with literal', () {
      // `1 => x` — value `1` is bound to `x`.
      final ast = parseRuby('1 => x');
      final ra = p1.findDescendant(ast, 'rightward_assignment');
      expect(ra, isNotNull, reason: 'expected rightward_assignment node');
      expect(p2.treeHasTokenValue(ra!, 'x'), isTrue,
          reason: 'expected binding name `x` in rightward_assignment');
      expect(p1.findDescendant(ra, 'expression'), isNotNull,
          reason: 'expected expression node holding the value');
    });

    test('parse rightward assignment with binary expression', () {
      // `1 + 2 => sum` — the LHS expression is a binary +.
      final ast = parseRuby('1 + 2 => sum');
      final ra = p1.findDescendant(ast, 'rightward_assignment');
      expect(ra, isNotNull, reason: 'expected rightward_assignment node');
      expect(p2.treeHasTokenValue(ra!, 'sum'), isTrue);
      // The expression child must hold the binary form (sum node).
      final expr = p1.findDescendant(ra, 'expression');
      expect(expr, isNotNull, reason: 'expression');
      expect(p1.findDescendant(expr!, 'sum'), isNotNull,
          reason: 'expected sum node inside rightward_assignment expression');
    });

    test('parse rightward assignment with call', () {
      // `foo(1, 2) => result` — call as LHS value.
      final ast = parseRuby('foo(1, 2) => result');
      final ra = p1.findDescendant(ast, 'rightward_assignment');
      expect(ra, isNotNull, reason: 'expected rightward_assignment node');
      expect(p2.treeHasTokenValue(ra!, 'result'), isTrue);
      final expr = p1.findDescendant(ra, 'expression');
      expect(expr, isNotNull, reason: 'expression');
      // The expression contains a method_call somewhere inside.
      expect(p1.findDescendant(expr!, 'method_call'), isNotNull,
          reason: 'expected method_call inside the LHS expression');
    });

    test('parse rightward assignment does not break normal assignment', () {
      // Regression: `x = 1` must still match `assignment`, not
      // rightward_assignment (which requires `=>`).
      final ast = parseRuby('x = 1');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull,
          reason: 'expected normal assignment to still match');
      expect(p1.findDescendant(ast, 'rightward_assignment'), isNull,
          reason: 'normal assignment must NOT match rightward_assignment');
    });

    test('parse case when still works after in clause addition', () {
      // Regression: extending the case_statement rule to accept
      // `in_clause` alongside `when_clause` must not break the
      // original Phase-6u `case … when … end` form.
      final ast =
          parseRuby('case x\nwhen 1\n  puts(1)\nwhen 2\n  puts(2)\nend');
      final cs = p1.findDescendant(ast, 'case_statement');
      expect(cs, isNotNull, reason: 'case_statement');
      // Two when_clauses, zero in_clauses.
      expect(p1.countChildRule(cs!, 'when_clause'), equals(2),
          reason: 'expected 2 when_clauses');
      expect(p1.countChildRule(cs, 'in_clause'), equals(0),
          reason: 'expected 0 in_clauses');
    });
  });

  group('phase 7f hash shorthand', () {
    List<ASTNode> hashEntries(ASTNode h) => [
          for (final c in h.children)
            if (c is ASTNode && c.ruleName == 'hash_entry') c,
        ];

    int exprChildren(ASTNode ent) => p1.countChildRule(ent, 'expression');

    test('parse hash value shorthand pure', () {
      // `{x:, y:}` — two value-omitted entries. Each `hash_entry`
      // should have a Name token + COLON token + NO `expression`
      // subnode (the new value-omitted shape).
      final ast = parseRuby('h = {x:, y:}');
      final h = p1.findDescendant(ast, 'hash_literal');
      expect(h, isNotNull, reason: 'expected hash_literal');
      final entries = hashEntries(h!);
      expect(entries.length, equals(2),
          reason: 'expected 2 hash_entry subnodes');
      for (final ent in entries) {
        expect(exprChildren(ent), equals(0),
            reason: 'value-omitted shorthand: expected 0 expression children');
      }
    });

    test('parse hash value shorthand mixed', () {
      // `{x:, y: 5}` — first entry is value-omitted, second is
      // explicit.
      final ast = parseRuby('h = {x:, y: 5}');
      final h = p1.findDescendant(ast, 'hash_literal');
      expect(h, isNotNull, reason: 'expected hash_literal');
      final entries = hashEntries(h!);
      expect(entries.length, equals(2),
          reason: 'expected 2 hash_entry subnodes');
      final counts = [for (final ent in entries) exprChildren(ent)];
      expect(counts, equals([0, 1]),
          reason:
              'expected first entry value-omitted (0 expr), second explicit (1 expr)');
    });

    test('parse hash value shorthand regression existing form', () {
      // Regression: extending hash_entry with `NAME COLON` must
      // NOT break the existing `{x: 1, y: 2}` form. Each entry
      // must still parse with exactly one `expression` child.
      final ast = parseRuby('h = {x: 1, y: 2}');
      final h = p1.findDescendant(ast, 'hash_literal');
      expect(h, isNotNull, reason: 'expected hash_literal');
      final entries = hashEntries(h!);
      expect(entries.length, equals(2));
      for (final ent in entries) {
        expect(exprChildren(ent), equals(1),
            reason: 'explicit shorthand: expected 1 expression child');
      }
    });
  });

  group('phase 8a op assign', () {
    test('parse modulo op assign', () {
      // `x %= 5` should parse as a single `assignment` node
      // carrying the fused `%=` operator token.
      final ast = parseRuby('x %= 5');
      final a = p1.findDescendant(ast, 'assignment');
      expect(a, isNotNull, reason: 'expected assignment');
      expect(a!.children.any((c) => c is Token && c.value == '%='), isTrue,
          reason: 'expected `%=` token under assignment');
    });

    test('parse power and shift op assigns', () {
      // Two assignments in one program — `x **= 2`, `x <<= 1` —
      // each parses as a separate `assignment` node, and each
      // carries its respective fused operator token.
      final ast = parseRuby('x **= 2\nx <<= 1');
      final stmts = childStatements(ast);
      expect(stmts.length, equals(2), reason: 'expected 2 statements');
      final ops = <String>[];
      for (final s in stmts) {
        final a = p1.findDescendant(s, 'assignment');
        if (a == null) continue;
        for (final c in a.children) {
          if (c is Token && (c.value == '**=' || c.value == '<<=')) {
            ops.add(c.value);
            break;
          }
        }
      }
      expect(ops, equals(['**=', '<<=']), reason: 'expected `**=` then `<<=`');
    });

    test('parse bitwise op assigns', () {
      // All three bitwise compound forms parse cleanly.
      for (final src in ['x &= 7', 'x |= 7', 'x ^= 7']) {
        final ast = parseRuby(src);
        final a = p1.findDescendant(ast, 'assignment');
        expect(a, isNotNull, reason: 'expected assignment in `$src`');
        expect(
            a!.children.any((c) =>
                c is Token &&
                (c.value == '&=' || c.value == '|=' || c.value == '^=')),
            isTrue,
            reason:
                'expected bitwise op-assign token under assignment in `$src`');
      }
    });

    test('parse plain assignment still works after 8a', () {
      // Regression — extending the `assignment` operator
      // alternation must not break the original `x = 5` form.
      final ast = parseRuby('x = 5');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull);
    });
  });

  group('phase 8a-2 rshift assign', () {
    test('parse right shift op assign', () {
      final ast = parseRuby('x >>= 1');
      final a = p1.findDescendant(ast, 'assignment');
      expect(a, isNotNull, reason: 'expected assignment');
      expect(a!.children.any((c) => c is Token && c.value == '>>='), isTrue,
          reason: 'expected `>>=` token under assignment');
    });

    test('parse left and right shift op assigns round trip', () {
      // Two statements, `x <<= 1` and `x >>= 1`, each parses to a
      // separate assignment with its respective fused operator
      // token.
      final ast = parseRuby('x <<= 1\nx >>= 1');
      final stmts = childStatements(ast);
      expect(stmts.length, equals(2));
      final ops = <String>[];
      for (final s in stmts) {
        final a = p1.findDescendant(s, 'assignment');
        if (a == null) continue;
        for (final c in a.children) {
          if (c is Token && (c.value == '<<=' || c.value == '>>=')) {
            ops.add(c.value);
            break;
          }
        }
      }
      expect(ops, equals(['<<=', '>>=']));
    });
  });
}
