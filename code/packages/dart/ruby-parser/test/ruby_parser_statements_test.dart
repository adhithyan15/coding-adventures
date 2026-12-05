/// Mirrors of the reference `ruby-parser` unit suite, part 8:
/// sigil variables, lambdas, begin/rescue, and statement ends.
library;

import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'ruby_parser_test.dart' as p1;
import 'ruby_parser_classes_test.dart' as p2 show treeHasTokenValue;

/// The rule names of [ast]'s top-level statements, in order.
List<String> statementRules(ASTNode ast) {
  final out = <String>[];
  for (final c in ast.children) {
    if (c is ASTNode && c.ruleName == 'statement') {
      for (final cc in c.children) {
        if (cc is ASTNode) {
          out.add(cc.ruleName);
          break;
        }
      }
    }
  }
  return out;
}

void main() {
  group('phase 6x sigil variables', () {
    test('parse instance var assignment', () {
      // `@a = 1` — ivar appears as a single NAME token at the
      // assignment LHS.
      final ast = parseRuby('@a = 1');
      final assn = p1.findDescendant(ast, 'assignment');
      expect(assn, isNotNull, reason: 'expected assignment node for `@a = 1`');
      // The LHS NAME value should include the `@` sigil.
      expect(p2.treeHasTokenValue(assn!, '@a'), isTrue,
          reason: 'expected `@a` token in assignment');
    });

    test('parse class var assignment', () {
      // `@@all = 0` — cvar via lexer's `@@`-prefixed Name token.
      final ast = parseRuby('@@all = 0');
      final assn = p1.findDescendant(ast, 'assignment');
      expect(assn, isNotNull,
          reason: 'expected assignment node for `@@all = 0`');
      expect(p2.treeHasTokenValue(assn!, '@@all'), isTrue,
          reason: 'expected `@@all` token in assignment');
    });

    test('parse global var assignment', () {
      // `$config = 1` — gvar via lexer's `$`-prefixed Name token.
      final ast = parseRuby('\$config = 1');
      final assn = p1.findDescendant(ast, 'assignment');
      expect(assn, isNotNull,
          reason: 'expected assignment node for `\$config = 1`');
      expect(p2.treeHasTokenValue(assn!, '\$config'), isTrue,
          reason: 'expected `\$config` token in assignment');
    });

    test('parse instance var in expression', () {
      // `puts(@a)` — ivar appears as a call_arg expression.
      final ast = parseRuby('puts(@a)');
      expect(p2.treeHasTokenValue(ast, '@a'), isTrue,
          reason: 'expected `@a` token in argument position');
      expect(p1.findDescendant(ast, 'method_call'), isNotNull,
          reason: 'expected method_call wrapping the puts(@a) invocation');
    });
  });

  group('phase 6w lambda', () {
    test('parse arrow lambda no params', () {
      // `-> { 1 }` — no params, brace block. Wrapped in an
      // assignment to dodge the bare-NAME-led statement ambiguity.
      final ast = parseRuby('f = -> { 1 }');
      final ll = p1.findDescendant(ast, 'lambda_literal');
      expect(ll, isNotNull, reason: 'expected lambda_literal node');
      expect(p2.treeHasTokenValue(ll!, '->'), isTrue,
          reason: 'expected `->` token');
      // No params subnode.
      expect(p1.findDescendant(ll, 'params'), isNull,
          reason: 'expected no params subnode for bare arrow');
      expect(p1.findDescendant(ll, 'block'), isNotNull);
    });

    test('parse arrow lambda with params', () {
      // `->(x, y) { x + y }` — two parens-params, brace block.
      final ast = parseRuby('f = ->(x, y) { x + y }');
      final ll = p1.findDescendant(ast, 'lambda_literal');
      expect(ll, isNotNull, reason: 'expected lambda_literal node');
      final p = p1.findDescendant(ll!, 'params');
      expect(p, isNotNull, reason: 'expected params subnode');
      expect(p1.countChildRule(p!, 'param'), equals(2),
          reason: 'expected 2 params');
    });

    test('parse arrow lambda inside call', () {
      // `each(->(x) { x })` — arrow lambda as a call arg.
      final ast = parseRuby('each(->(x) { x })');
      expect(p1.findDescendant(ast, 'lambda_literal'), isNotNull,
          reason: 'expected lambda_literal inside call args');
    });

    test('parse lambda keyword with brace block', () {
      // `lambda { |x| x + 1 }` — keyword form, uses
      // method_with_block.
      final ast = parseRuby('lambda { |x| x + 1 }');
      // Should NOT be a lambda_literal (that's the arrow form);
      // it's a method_with_block instead.
      expect(p1.findDescendant(ast, 'lambda_literal'), isNull,
          reason: 'lambda keyword form should NOT parse as lambda_literal');
      expect(p1.findDescendant(ast, 'method_with_block'), isNotNull,
          reason: 'expected method_with_block for lambda keyword form');
    });
  });

  group('phase 6v begin rescue', () {
    test('parse begin with rescue', () {
      final ast = parseRuby('begin\n  x = 1\nrescue\n  x = 2\nend');
      final b = p1.findDescendant(ast, 'begin_statement');
      expect(b, isNotNull, reason: 'expected begin_statement node');
      expect(p1.findDescendant(b!, 'rescue_clause'), isNotNull,
          reason: 'expected rescue_clause');
      expect(p1.findDescendant(b, 'ensure_clause'), isNull,
          reason: 'expected no ensure_clause');
    });

    test('parse begin with rescue typed and var', () {
      // `rescue StandardError => e` — exception type and binding var.
      final ast =
          parseRuby('begin\n  x = 1\nrescue StandardError => e\n  x = 2\nend');
      final rc = p1.findDescendant(ast, 'rescue_clause');
      expect(rc, isNotNull, reason: 'expected rescue_clause');
      // Exception list present.
      expect(p1.findDescendant(rc!, 'exception_list'), isNotNull,
          reason: 'expected exception_list under rescue_clause');
      // Arrow token present.
      expect(p2.treeHasTokenValue(rc, '=>'), isTrue,
          reason: 'expected `=>` token');
      // The variable `e` is somewhere in the rescue subtree.
      expect(p2.treeHasTokenValue(rc, 'e'), isTrue,
          reason: 'expected `e` token');
    });
  });

  group('statement ends', () {
    test('parse for loop with and without do', () {
      final ast = parseRuby(
          'for x in [1, 2]\n  puts x\nend\nfor i in 0...3 do\n  puts i\nend\n');
      expect(statementRules(ast), equals(['for_statement', 'for_statement']));
      final f = p1.findDescendant(ast, 'for_statement');
      expect(f, isNotNull, reason: 'for_statement');
      expect(p2.treeHasTokenValue(f!, 'x'), isTrue,
          reason: 'the loop variable');
      expect(p1.findDescendant(f, 'array_literal'), isNotNull,
          reason: 'the iterable');
    });

    test('parse rescue arrow without an exception class', () {
      // `rescue => e` used to match a bare `rescue` and leave `=>
      // e` as a paren-less call statement in the clause body.
      final ast = parseRuby('begin\n  x = 1\nrescue => e\n  y = 2\nend');
      final rc = p1.findDescendant(ast, 'rescue_clause');
      expect(rc, isNotNull, reason: 'expected rescue_clause');
      expect(p1.findDescendant(rc!, 'exception_list'), isNull);
      final direct = [
        for (final c in rc.children)
          if (c is Token) c.value,
      ];
      expect(direct, equals(['rescue', '=>', 'e']),
          reason: 'the binding is the clause\'s own');
      expect(p1.findDescendant(rc, 'method_call_no_paren'), isNull);
    });

    test('parse call plus name as a statement', () {
      // `f() + f` at the start of a statement, inside a lambda and
      // a block, and before a modifier: a whole expression, not a
      // call followed by a stray `+`.
      for (final src in [
        'f() + f',
        'g = ->(f) { f() + f }',
        '[1].each { |f| f() * f }',
        'f() - 1 if c',
        'f() == 2',
      ]) {
        final ast = parseRuby(src);
        expect(statementRules(ast).length, equals(1), reason: '"$src"');
      }
      // A call alone is still a `method_call` statement.
      expect(statementRules(parseRuby('f(1)\ng(2)')),
          equals(['method_call', 'method_call']));
    });

    test('parse bracket on a new line starts a new statement', () {
      final ast = parseRuby('x = 5\n[1].each { |v| puts v }');
      expect(statementRules(ast).length, equals(2));
      expect(p1.findDescendant(ast, 'index_suffix'), isNull);
      // On the same line it is still an index.
      final ast2 = parseRuby('x = a[1]');
      expect(p1.findDescendant(ast2, 'index_suffix'), isNotNull);
    });

    test('parse sign or paren on a new line starts a new statement', () {
      expect(
          statementRules(parseRuby('x = 5\n-1\ny = 6\n+2\nz = foo\n(3)\n')),
          equals([
            'assignment',
            'expression_stmt',
            'assignment',
            'expression_stmt',
            'assignment',
            'expression_stmt'
          ]));
      final ast = parseRuby('x = 5\n-1');
      expect(p1.findDescendant(ast, 'unary_minus'), isNotNull);
      expect(p1.findDescendant(ast, 'method_call'), isNull);
      expect(statementRules(parseRuby('x = 5 -\n1')), equals(['assignment']));
      // `f(1).g` newline `-1`: the whole call is the first statement.
      expect(statementRules(parseRuby('f(1).g\n-1')),
          equals(['method_call', 'expression_stmt']));
      // An untagged `+` is never unary: `super + 1` is a sum.
      final ast2 = parseRuby('super + 1');
      expect(p1.findDescendant(ast2, 'unary_plus'), isNull);
    });

    test('parse a lone name is a whole statement', () {
      expect(
          statementRules(parseRuby('puts\nputs 2\nfoo\n(1)\n')),
          equals([
            'expression_stmt',
            'method_call_no_paren',
            'expression_stmt',
            'expression_stmt'
          ]));
    });

    test('parse a keyword ending its line takes no arguments', () {
      for (final src in [
        'super\nputs "hi"',
        'super; setup',
        'x = super\nputs x',
      ]) {
        final ast = parseRuby(src);
        expect(p1.findDescendant(ast, 'super_args'), isNull, reason: '"$src"');
        expect(statementRules(ast).length, equals(2), reason: '"$src"');
      }
      for (final src in ['yield\nputs "x"', 'yield; foo']) {
        final ast = parseRuby(src);
        expect(p1.findDescendant(ast, 'yield_args'), isNull, reason: '"$src"');
        final rules = statementRules(ast);
        expect((rules.length, rules[0]), equals((2, 'yield_statement')),
            reason: '"$src"');
      }
      for (final entry in [
        ('return\n42', 'return_statement'),
        ('return; 42', 'return_statement'),
        ('break\nx', 'break_statement'),
        ('next; x', 'next_statement'),
      ]) {
        final ast = parseRuby(entry.$1);
        final stmt = p1.findDescendant(ast, entry.$2);
        expect(stmt, isNotNull, reason: entry.$2);
        expect(p1.findDescendant(stmt!, 'expression'), isNull,
            reason: '"${entry.$1}"');
        expect(statementRules(ast).length, equals(2), reason: '"${entry.$1}"');
      }
      // Arguments on the keyword's own line are still its arguments.
      expect(p1.findDescendant(parseRuby('super 1\nputs 2'), 'super_args'),
          isNotNull);
      expect(
          p1.findDescendant(parseRuby('return 42'), 'expression'), isNotNull);
    });

    test('parse then after a condition', () {
      for (final entry in [
        ('if c then foo; bar end', 'if_statement'),
        ('unless c then foo end', 'unless_statement'),
        ('if a\n  1\nelsif b then 2\nend', 'elsif_clause'),
        ('case a\nwhen 1 then foo; bar\nend', 'when_clause'),
      ]) {
        final ast = parseRuby(entry.$1);
        final node = p1.findDescendant(ast, entry.$2);
        expect(node, isNotNull, reason: '"${entry.$1}"');
        expect(p2.treeHasTokenValue(node!, 'then'), isTrue,
            reason: '"${entry.$1}"');
        expect(p1.findDescendant(ast, 'method_call_no_paren'), isNull,
            reason: '"${entry.$1}"');
      }
    });

    test('parse a jump with a modifier', () {
      for (final entry in [
        ('def f(c)\n  return 1 if c\n  2\nend', 'return_statement'),
        ('while true\n  next if c\n  puts 1\nend', 'next_statement'),
        ('while true\n  break unless c\nend', 'break_statement'),
      ]) {
        final ast = parseRuby(entry.$1);
        final modifier = p1.findDescendant(ast, 'modifier_statement');
        expect(modifier, isNotNull, reason: '"${entry.$1}"');
        expect(p1.findDescendant(modifier!, entry.$2), isNotNull,
            reason: '"${entry.$1}"');
        expect(p1.findDescendant(ast, 'if_statement'), isNull,
            reason: '"${entry.$1}"');
        expect(p2.treeHasTokenValue(modifier, 'puts'), isFalse,
            reason: '"${entry.$1}": the next line is its own statement');
      }
      // A jump with no modifier is still a plain statement.
      final ast = parseRuby('def f\n  return 1\nend');
      expect(p1.findDescendant(ast, 'modifier_statement'), isNull);
      expect(p1.findDescendant(ast, 'return_statement'), isNotNull);
    });
  });
}
