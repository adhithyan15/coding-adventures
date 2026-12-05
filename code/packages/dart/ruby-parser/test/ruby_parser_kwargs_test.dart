/// Mirrors of the reference `ruby-parser` unit suite, part 13:
/// keyword params/args, def receivers, super expressions, the depth
/// guard, and bare operators.
library;

import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'ruby_parser_test.dart' as p1;

/// Collect the `param` subnodes of the first `def_statement`'s
/// `params`.
List<ASTNode> defParamNodes(ASTNode ast) {
  final def = p1.findStatementInner(ast, 'def_statement')!;
  ASTNode? params;
  for (final c in def.children) {
    if (c is ASTNode && c.ruleName == 'params') {
      params = c;
    }
  }
  return [
    for (final c in params!.children)
      if (c is ASTNode && c.ruleName == 'param') c,
  ];
}

/// Does this `param` node carry a single-colon token (⇒ keyword
/// param)?
bool paramHasColon(ASTNode param) => param.children
    .any((c) => c is Token && c.type == TokenType.colon && c.value == ':');

/// Does this `param` node carry a trailing `expression` (⇒ has a
/// default)?
bool paramHasExpression(ASTNode param) =>
    param.children.any((c) => c is ASTNode && c.ruleName == 'expression');

void main() {
  group('phase kw7 kwargs', () {
    test('parse required keyword param', () {
      // `def f(a:)` — a required keyword param: COLON present, no
      // default.
      final ast = parseRuby('def f(a:)\nend');
      final params = defParamNodes(ast);
      expect(params.length, equals(1));
      expect(paramHasColon(params[0]), isTrue,
          reason: 'keyword param must carry a colon');
      expect(paramHasExpression(params[0]), isFalse,
          reason: 'required keyword param must have NO default expression');
    });

    test('parse optional keyword param', () {
      // `def f(a: 1)` — an optional keyword param: COLON + default
      // expr.
      final ast = parseRuby('def f(a: 1)\nend');
      final params = defParamNodes(ast);
      expect(params.length, equals(1));
      expect(paramHasColon(params[0]), isTrue,
          reason: 'keyword param must carry a colon');
      expect(paramHasExpression(params[0]), isTrue,
          reason: 'optional keyword param must carry a default expression');
    });

    test('parse mixed positional and keyword params', () {
      // `def f(a, b:, c: 2)` — one positional required, one
      // required keyword, one optional keyword.
      final ast = parseRuby('def f(a, b:, c: 2)\nend');
      final params = defParamNodes(ast);
      expect(params.length, equals(3), reason: 'expected three params');
      // a — positional: no colon, no default.
      expect(paramHasColon(params[0]), isFalse);
      expect(paramHasExpression(params[0]), isFalse);
      // b — required keyword: colon, no default.
      expect(paramHasColon(params[1]), isTrue);
      expect(paramHasExpression(params[1]), isFalse);
      // c — optional keyword: colon + default.
      expect(paramHasColon(params[2]), isTrue);
      expect(paramHasExpression(params[2]), isTrue);
    });

    test('parse keyword call arg', () {
      // `f(x: 1)` — a keyword call arg. The `call_arg` node must
      // carry a NAME token, a COLON token, and an `expression`
      // child.
      final ast = parseRuby('f(x: 1)');
      final callArg = p1.findDescendant(ast, 'call_arg');
      expect(callArg, isNotNull, reason: 'expected call_arg');
      String? name;
      for (final c in callArg!.children) {
        if (c is Token && c.type == TokenType.name) {
          name = c.value;
        }
      }
      expect(name, equals('x'), reason: 'keyword arg name must be `x`');
      expect(
          callArg.children.any(
              (c) => c is Token && c.type == TokenType.colon && c.value == ':'),
          isTrue,
          reason: 'keyword call arg must carry a colon token');
      expect(
          callArg.children
              .any((c) => c is ASTNode && c.ruleName == 'expression'),
          isTrue,
          reason: 'keyword call arg must carry a value expression');
    });

    test('parse positional then keyword call args', () {
      // `f(1, y: 2)` — a positional arg followed by a keyword arg.
      // Two `call_arg` nodes: the first has NO colon
      // (positional), the second has a colon (keyword).
      final ast = parseRuby('f(1, y: 2)');
      final methodCall = p1.findDescendant(ast, 'method_call');
      expect(methodCall, isNotNull, reason: 'expected method_call');
      final callArgs = [
        for (final c in methodCall!.children)
          if (c is ASTNode && c.ruleName == 'call_arg') c,
      ];
      expect(callArgs.length, equals(2), reason: 'expected two call_args');
      bool colon(ASTNode ca) => ca.children.any(
          (c) => c is Token && c.type == TokenType.colon && c.value == ':');
      expect(colon(callArgs[0]), isFalse,
          reason: 'first arg is positional (no colon)');
      expect(colon(callArgs[1]), isTrue,
          reason: 'second arg is a keyword (colon)');
    });
  });

  group('def receivers', () {
    test('parse def self method', () {
      final ast = parseRuby('def self.zero\nend');
      final def = p1.findDescendant(ast, 'def_statement');
      expect(def, isNotNull, reason: 'expected def_statement');
      final recv = p1.findDescendant(def!, 'def_receiver');
      expect(recv, isNotNull, reason: 'expected def_receiver');
      // The receiver holds `self` (a KEYWORD token) via
      // singleton_receiver.
      final sr = p1.findDescendant(recv!, 'singleton_receiver');
      expect(sr, isNotNull, reason: 'singleton_receiver');
      expect(sr!.children.any((c) => c is Token && c.value == 'self'), isTrue,
          reason: 'def self.m receiver must be `self`');
    });

    test('parse def const method with params', () {
      final ast = parseRuby('def Foo.bar(x)\nend');
      final def = p1.findDescendant(ast, 'def_statement');
      expect(def, isNotNull, reason: 'expected def_statement');
      final recv = p1.findDescendant(def!, 'def_receiver');
      expect(recv, isNotNull, reason: 'expected def_receiver');
      final sr = p1.findDescendant(recv!, 'singleton_receiver');
      expect(sr, isNotNull, reason: 'singleton_receiver');
      expect(sr!.children.any((c) => c is Token && c.value == 'Foo'), isTrue,
          reason: 'def Foo.bar receiver must be `Foo`');
      // The parameter `x` is still parsed under a `params` node.
      expect(p1.findDescendant(def, 'params'), isNotNull,
          reason: 'expected params');
    });

    test('parse def no receiver unchanged', () {
      final ast = parseRuby('def zero\n  0\nend');
      final def = p1.findDescendant(ast, 'def_statement');
      expect(def, isNotNull, reason: 'expected def_statement');
      expect(p1.findDescendant(def!, 'def_receiver'), isNull,
          reason: 'plain `def m` must have NO def_receiver node');
    });

    test('parse endless def self method', () {
      final ast = parseRuby('def self.zero = 0');
      final def = p1.findDescendant(ast, 'endless_def_statement');
      expect(def, isNotNull, reason: 'expected endless_def_statement');
      expect(p1.findDescendant(def!, 'def_receiver'), isNotNull,
          reason: 'def self.zero = 0 must carry a def_receiver');
    });
  });

  group('super expressions', () {
    test('parse super as assignment rhs', () {
      final ast = parseRuby('x = super');
      final sup = p1.findDescendant(ast, 'super_expr');
      expect(sup, isNotNull, reason: 'expected super_expr');
      expect(p1.findDescendant(sup!, 'super_args'), isNull,
          reason: 'bare super (expr) must have NO super_args node');
    });

    test('parse super plus expr', () {
      final ast = parseRuby('super + 1');
      final sup = p1.findDescendant(ast, 'super_expr');
      expect(sup, isNotNull, reason: 'expected super_expr');
      expect(p1.findDescendant(sup!, 'super_args'), isNull,
          reason: '`super + 1` — super must be bare (no super_args)');
      // The `+ 1` lives outside super_expr, under a `sum`.
      expect(p1.findDescendant(ast, 'sum'), isNotNull,
          reason: 'expected a sum node');
    });

    test('parse super as call arg', () {
      final ast = parseRuby('puts(super)');
      expect(p1.findDescendant(ast, 'super_expr'), isNotNull,
          reason: 'super inside puts(...) must parse as super_expr');
    });

    test('parse super string concat', () {
      final ast = parseRuby('super + " tail"');
      expect(p1.findDescendant(ast, 'super_expr'), isNotNull,
          reason: 'expected super_expr');
    });
  });

  group('depth guard', () {
    test('deeply nested input trips the guard', () {
      // 5000 nested parens: the MAX_RULE_DEPTH guard (180) must
      // trip with a GrammarParseError long before native overflow.
      // (The reference runs this on a spawned thread to prove no
      // abort; Dart raises catchable errors instead of aborting.)
      final src = 'x = ${'(' * 5000}1${')' * 5000}';
      expect(() => createRubyParser(src).parse(),
          throwsA(isA<GrammarParseError>()));
    });

    test('reasonable nesting stays under the cap', () {
      final src = 'x = ${'(' * 10}1${')' * 10}';
      final ast = createRubyParser(src).parse();
      expect(ast.ruleName, equals('program'));
    });
  });

  group('bare operators', () {
    test('bare comparison statement parses as one statement', () {
      for (final op in ['<', '>', '<=', '>=', '!=', '&&', '||', '==']) {
        final ast = parseRuby('x = 3\nx $op 2\n');
        p1.assertProgramRoot(ast);
        expect(p1.countStatements(ast), equals(2),
            reason: 'operator `$op` should parse as one statement');
      }
    });
  });
}
