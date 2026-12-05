/// Mirrors of the reference `ruby-parser` unit suite, part 9:
/// rescue/case, yield splats, interpolation, numeric literals,
/// backticks.
library;

import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'ruby_parser_test.dart' as p1;
import 'ruby_parser_classes_test.dart' as p2 show treeHasTokenValue;
import 'ruby_parser_statements_test.dart' show statementRules;

void main() {
  group('rescue class list', () {
    test('parse rescue class list ends at the line break', () {
      final ast = parseRuby('begin\n  raise Boom\nrescue Boom\n  puts 40\nend');
      final rc = p1.findDescendant(ast, 'rescue_clause');
      expect(rc, isNotNull, reason: 'rescue_clause');
      final el = p1.findDescendant(rc!, 'exception_list');
      expect(el, isNotNull, reason: 'exception_list');
      expect(p2.treeHasTokenValue(el!, 'Boom'), isTrue);
      expect(p2.treeHasTokenValue(el, 'puts'), isFalse);
      expect(p1.findDescendant(rc, 'method_call_no_paren'), isNotNull,
          reason: '`puts 40` is the body');
      final ast2 =
          parseRuby('def risky; raise "x"; rescue => e; "rescued"; end');
      expect(p1.findDescendant(ast2, 'rescue_clause'), isNotNull);
    });

    test('parse locals spelled like the lexer tags', () {
      // The line-start tag is `[ line start`, a value no name can
      // spell. `if_modifier` is only ever matched positively, after
      // a complete expression, so a local of that name is
      // unaffected too.
      final ast = parseRuby(
          'lbracket_line_start = 1\nputs lbracket_line_start\nif_modifier = 2\nputs if_modifier\nx = a[if_modifier]\n');
      expect(
          statementRules(ast),
          equals([
            'assignment',
            'method_call_no_paren',
            'assignment',
            'method_call_no_paren',
            'assignment'
          ]));
    });
  });

  group('phase 16 rescue', () {
    test('parse begin multi type rescue', () {
      // Phase 16b — `rescue Foo, Bar => e` parses with an
      // `exception_list` carrying BOTH class Name tokens.
      final ast =
          parseRuby('begin\n  x = 1\nrescue Foo, Bar => e\n  y = 2\nend');
      final rc = p1.findDescendant(ast, 'rescue_clause');
      expect(rc, isNotNull, reason: 'expected rescue_clause');
      final el = p1.findDescendant(rc!, 'exception_list');
      expect(el, isNotNull, reason: 'expected exception_list');
      expect(p2.treeHasTokenValue(el!, 'Foo'), isTrue,
          reason: 'expected `Foo` exception type');
      expect(p2.treeHasTokenValue(el, 'Bar'), isTrue,
          reason: 'expected `Bar` exception type');
      expect(p2.treeHasTokenValue(rc, '=>'), isTrue,
          reason: 'expected `=>` token');
      expect(p2.treeHasTokenValue(rc, 'e'), isTrue,
          reason: 'expected binding `e`');
    });

    test('parse begin multiple rescue clauses', () {
      // Phase 16b — two `rescue` clauses parse as two distinct
      // `rescue_clause` nodes under the begin_statement.
      final ast = parseRuby('begin\n'
          '  x = 1\n'
          'rescue TypeError => e\n'
          '  y = 2\n'
          'rescue NameError => f\n'
          '  z = 3\n'
          'end');
      final b = p1.findDescendant(ast, 'begin_statement');
      expect(b, isNotNull, reason: 'expected begin_statement node');
      final clauseCount = p1.countChildRule(b!, 'rescue_clause');
      expect(clauseCount, equals(2),
          reason: 'expected two rescue_clause nodes; got $clauseCount');
    });

    test('parse begin with ensure', () {
      final ast = parseRuby('begin\n  x = 1\nensure\n  cleanup = 1\nend');
      final b = p1.findDescendant(ast, 'begin_statement');
      expect(b, isNotNull, reason: 'expected begin_statement node');
      expect(p1.findDescendant(b!, 'ensure_clause'), isNotNull,
          reason: 'expected ensure_clause');
    });

    test('parse begin with rescue and ensure', () {
      // Full form: body + rescue + ensure.
      final ast =
          parseRuby('begin\n  x = 1\nrescue\n  x = 2\nensure\n  x = 3\nend');
      final b = p1.findDescendant(ast, 'begin_statement');
      expect(b, isNotNull, reason: 'expected begin_statement node');
      expect(p1.countChildRule(b!, 'rescue_clause'), equals(1),
          reason: 'expected 1 rescue_clause');
      expect(p1.findDescendant(b, 'ensure_clause'), isNotNull,
          reason: 'expected ensure_clause');
    });

    test('parse begin ensure multiple statements', () {
      // Phase 16c — an ensure clause with several statements
      // collects them all under the `ensure_clause` node
      // (negative-lookahead repetition stops at `end`).
      final ast = parseRuby('begin\n  x = 1\nensure\n  a = 1\n  b = 2\nend');
      final ec = p1.findDescendant(ast, 'ensure_clause');
      expect(ec, isNotNull, reason: 'expected ensure_clause');
      expect(p1.countChildRule(ec!, 'statement'), equals(2),
          reason: 'expected 2 ensure-body statements');
    });

    test('parse raise with class and message', () {
      // Phase 16d — `raise Foo, "boom"` parses as a paren-less
      // method call carrying the `raise` head Name and both
      // arguments.
      final ast = parseRuby('raise Foo, "boom"');
      final mc = p1.findDescendant(ast, 'method_call_no_paren');
      expect(mc, isNotNull, reason: 'expected method_call_no_paren');
      expect(p2.treeHasTokenValue(mc!, 'raise'), isTrue,
          reason: 'expected `raise` head token');
      expect(p2.treeHasTokenValue(mc, 'Foo'), isTrue,
          reason: 'expected exception class `Foo`');
    });
  });

  group('case', () {
    test('parse case single when', () {
      // Smallest form: one when clause, no else.
      final ast = parseRuby('case x\nwhen 1\n  y = 1\nend');
      final cs = p1.findDescendant(ast, 'case_statement');
      expect(cs, isNotNull, reason: 'expected case_statement node');
      expect(p1.countChildRule(cs!, 'when_clause'), equals(1),
          reason: 'expected 1 when_clause');
      // No else_clause.
      expect(p1.findDescendant(cs, 'else_clause'), isNull,
          reason: 'expected no else_clause');
    });

    test('parse case multiple whens and else', () {
      final ast = parseRuby(
          'case x\nwhen 1\n  a = 1\nwhen 2\n  a = 2\nelse\n  a = 3\nend');
      final cs = p1.findDescendant(ast, 'case_statement');
      expect(cs, isNotNull, reason: 'expected case_statement node');
      expect(p1.countChildRule(cs!, 'when_clause'), equals(2),
          reason: 'expected 2 when_clauses');
      expect(p1.findDescendant(cs, 'else_clause'), isNotNull,
          reason: 'expected else_clause');
    });

    test('parse when with multiple values', () {
      // `when 1, 2, 3` — comma-separated value list inside one
      // clause.
      final ast = parseRuby('case x\nwhen 1, 2, 3\n  a = 1\nend');
      final wc = p1.findDescendant(ast, 'when_clause');
      expect(wc, isNotNull, reason: 'expected when_clause node');
      expect(p1.countChildRule(wc!, 'expression'), equals(3),
          reason: 'expected 3 when values');
    });
  });

  group('yield splat', () {
    test('parse yield with splat arg', () {
      // `yield *arr` — splat arg reuses Phase 6s's call_arg shape.
      final ast = parseRuby('yield(*arr)');
      final y = p1.findDescendant(ast, 'yield_statement');
      expect(y, isNotNull, reason: 'expected yield_statement node');
      final ca = p1.findDescendant(y!, 'call_arg');
      expect(ca, isNotNull, reason: 'expected call_arg');
      expect(p2.treeHasTokenValue(ca!, '*'), isTrue,
          reason: 'expected `*` splat prefix in yield arg');
      expect(p2.treeHasTokenValue(ca, 'arr'), isTrue);
    });
  });

  group('phase 6y interpolation', () {
    test('parse interpolated string assignment', () {
      // `x = "hello #{name}"` — interpolation on the RHS of an
      // assignment. The whole literal is one STRING token, so the
      // grammar treats it identically to a plain string.
      final ast = parseRuby('x = "hello #{name}"');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull,
          reason: 'expected an assignment node for `x = "...#{name}"`');
      // The raw token value (with `#{...}` preserved) must be
      // present in the tree.
      expect(p2.treeHasTokenValue(ast, 'hello #{name}'), isTrue,
          reason:
              'expected the verbatim interpolated string token in the parse tree');
    });

    test('parse interpolated string in call arg', () {
      // `puts("sum=#{1+2}")` — interpolation body is an arbitrary
      // expression; lexer brace-tracking keeps the `{...}` balanced.
      final ast = parseRuby('puts("sum=#{1+2}")');
      expect(p1.findDescendant(ast, 'method_call'), isNotNull,
          reason: 'expected a method_call node wrapping puts(...)');
      expect(p2.treeHasTokenValue(ast, 'sum=#{1+2}'), isTrue,
          reason: 'expected the verbatim interpolation-bearing string token');
    });

    test('parse interpolated string only interp', () {
      // `x = "#{name}"` — the entire string is a single `#{...}`.
      // Lowering should emit only the interp expression with no
      // surrounding literal text; here we only verify the grammar
      // accepts it.
      final ast = parseRuby('x = "#{name}"');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull,
          reason: 'expected an assignment node');
      expect(p2.treeHasTokenValue(ast, '#{name}'), isTrue,
          reason: 'expected `#{name}` token value preserved verbatim');
    });

    test('parse interpolated string multiple segments', () {
      // `x = "a=#{a}, b=#{b}"` — multiple `#{...}` interp markers
      // with literal text bridging them.
      final ast = parseRuby('x = "a=#{a}, b=#{b}"');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull);
      expect(p2.treeHasTokenValue(ast, 'a=#{a}, b=#{b}'), isTrue);
    });
  });

  group('phase 6z numeric literals', () {
    test('parse float literal assignment', () {
      // `x = 1.5` — float on RHS.
      final ast = parseRuby('x = 1.5');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull,
          reason: 'expected assignment node for float RHS');
      expect(p2.treeHasTokenValue(ast, '1.5'), isTrue,
          reason: 'expected fused `1.5` NUMBER token in the tree');
    });

    test('parse float literal with exponent', () {
      // `x = 1.5e-3` — fractional + signed exponent.
      final ast = parseRuby('x = 1.5e-3');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull);
      expect(p2.treeHasTokenValue(ast, '1.5e-3'), isTrue,
          reason: 'expected fused `1.5e-3` NUMBER token');
    });

    test('parse hex integer literal', () {
      // `x = 0xDEAD_BEEF` — hex literal with underscore separator.
      final ast = parseRuby('x = 0xDEAD_BEEF');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull);
      expect(p2.treeHasTokenValue(ast, '0xDEAD_BEEF'), isTrue,
          reason: 'expected fused hex literal in tree');
    });

    test('parse binary integer literal', () {
      // `x = 0b1010` — binary literal.
      final ast = parseRuby('x = 0b1010');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull);
      expect(p2.treeHasTokenValue(ast, '0b1010'), isTrue);
    });

    test('parse octal integer literal', () {
      // `x = 0o17` — octal literal. Decimal value 15.
      final ast = parseRuby('x = 0o17');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull);
      expect(p2.treeHasTokenValue(ast, '0o17'), isTrue);
    });
  });

  group('phase 7a backtick', () {
    test('parse backtick command literal assignment', () {
      // `x = `ls -la`` — backtick on RHS of an assignment.
      final ast = parseRuby('x = `ls -la`');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull,
          reason: 'expected assignment node for backtick RHS');
      expect(p2.treeHasTokenValue(ast, '`ls -la`'), isTrue,
          reason: 'expected backtick-wrapped lexeme `` `ls -la` `` in tree');
    });

    test('parse backtick command literal in call arg', () {
      // `puts(`pwd`)` — backtick as a method-call argument.
      final ast = parseRuby('puts(`pwd`)');
      expect(p1.findDescendant(ast, 'method_call'), isNotNull,
          reason: 'expected method_call node');
      expect(p2.treeHasTokenValue(ast, '`pwd`'), isTrue);
    });

    test('parse empty backtick command literal', () {
      // `x = ``` — empty body.
      final ast = parseRuby('x = ``');
      expect(p1.findDescendant(ast, 'assignment'), isNotNull);
    });
  });
}
