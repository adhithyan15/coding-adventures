/// Mirrors of the reference `ruby-parser` unit suite, part 1:
/// budgets, basics, method definitions, conditionals, loops, array /
/// hash / symbol literals.
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart'
    show maxSourceBytes, tokenizeRuby;
import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

void assertProgramRoot(ASTNode ast) {
  expect(ast.ruleName, equals('program'),
      reason: "Expected root rule 'program', got '${ast.ruleName}'");
}

int countStatements(ASTNode ast) => [
      for (final child in ast.children)
        if (child is ASTNode && child.ruleName == 'statement') child,
    ].length;

/// The first `def_statement` node in a parsed program, if any.
ASTNode? findDefStatement(ASTNode ast) {
  for (final child in ast.children) {
    if (child is ASTNode && child.ruleName == 'statement') {
      for (final inner in child.children) {
        if (inner is ASTNode && inner.ruleName == 'def_statement') {
          return inner;
        }
      }
    }
  }
  return null;
}

ASTNode? findStatementInner(ASTNode ast, String rule) {
  for (final child in ast.children) {
    if (child is ASTNode && child.ruleName == 'statement') {
      for (final inner in child.children) {
        if (inner is ASTNode && inner.ruleName == rule) {
          return inner;
        }
      }
    }
  }
  return null;
}

/// Walk the AST looking for the first node whose rule name matches.
ASTNode? findDescendant(ASTNode node, String rule) {
  for (final c in node.children) {
    if (c is ASTNode) {
      if (c.ruleName == rule) {
        return c;
      }
      final found = findDescendant(c, rule);
      if (found != null) {
        return found;
      }
    }
  }
  return null;
}

int countChildRule(ASTNode node, String rule) => [
      for (final c in node.children)
        if (c is ASTNode && c.ruleName == rule) c,
    ].length;

String? firstTokenValue(ASTNode node, String type) {
  for (final c in node.children) {
    if (c is Token && c.type == type) {
      return c.value;
    }
  }
  return null;
}

void main() {
  group('budgets', () {
    test('try create refuses source past the lexer budget', () {
      final source = ' ' * (maxSourceBytes + 1);
      try {
        tryCreateRubyParser(source);
        fail('expected refusal');
      } on String catch (e) {
        expect(
            e,
            equals(
                'ruby lexer: source bytes (${maxSourceBytes + 1}) exceed the limit of $maxSourceBytes'));
      }
    });

    test('budget refusal tokens fail to parse', () {
      bool parses(List<Token> tokens) {
        try {
          GrammarParser(tokens, unversionedParserGrammar(),
                  options: GrammarParserOptions(maxDepth: maxRuleDepth))
              .parse();
        } on GrammarParseError {
          return false;
        }
        return true;
      }

      expect(parses(tokenizeRuby('')), isTrue,
          reason: 'a lone Eof is the empty program');
      final refused = tokenizeRuby(' ' * (maxSourceBytes + 1));
      expect(parses(refused), isFalse, reason: 'the refusal must not parse');
    });
  });

  group('basics', () {
    test('parse assignment', () {
      final ast = parseRuby('x = 1');
      assertProgramRoot(ast);
      final stmtCount = countStatements(ast);
      expect(stmtCount, greaterThanOrEqualTo(1),
          reason: 'Expected at least 1 statement, got $stmtCount');
    });

    test('parse expression', () {
      final ast = parseRuby('1 + 2');
      assertProgramRoot(ast);
      expect(ast.children, isNotEmpty, reason: 'AST should have children');
    });

    test('parse multiple statements', () {
      final source = 'x = 1\ny = 2\nz = x + y';
      final ast = parseRuby(source);
      assertProgramRoot(ast);
      final stmtCount = countStatements(ast);
      expect(stmtCount, greaterThanOrEqualTo(3),
          reason: 'Expected at least 3 statements, got $stmtCount');
    });

    test('parse empty program', () {
      final ast = parseRuby('');
      assertProgramRoot(ast);
    });

    test('create parser', () {
      final parser = createRubyParser('x = 1');
      final ASTNode ast;
      try {
        ast = parser.parse();
      } on GrammarParseError catch (e) {
        fail('Parser should succeed: $e');
      }
      expect(ast.ruleName, equals('program'));
    });

    test('parse method call', () {
      final source = 'puts(42)';
      final ast = parseRuby(source);
      assertProgramRoot(ast);
      expect(ast.children, isNotEmpty);
    });
  });

  group('phase 6a method definitions', () {
    test('parse def no params no body', () {
      final ast = parseRuby('def foo()\nend');
      assertProgramRoot(ast);
      final def = findDefStatement(ast);
      expect(def, isNotNull, reason: 'expected def_statement');
      expect(firstTokenValue(def!, TokenType.name), equals('foo'));
    });

    test('parse def with params', () {
      final ast = parseRuby('def add(x, y)\nend');
      assertProgramRoot(ast);
      final def = findDefStatement(ast);
      expect(def, isNotNull, reason: 'expected def_statement');
      ASTNode? paramsNode;
      for (final c in def!.children) {
        if (c is ASTNode && c.ruleName == 'params') {
          paramsNode = c;
        }
      }
      expect(paramsNode, isNotNull, reason: 'expected params subnode');
      // Phase 6s: each parameter is wrapped in a `param` subnode.
      final names = <String>[];
      for (final c in paramsNode!.children) {
        if (c is ASTNode && c.ruleName == 'param') {
          final name = firstTokenValue(c, TokenType.name);
          if (name != null) {
            names.add(name);
          }
        }
      }
      expect(names, equals(['x', 'y']));
    });

    test('parse def with body', () {
      final ast = parseRuby('def add(x, y)\n  x + y\nend');
      assertProgramRoot(ast);
      final def = findDefStatement(ast);
      expect(def, isNotNull, reason: 'expected def_statement');
      final bodyStmts = countChildRule(def!, 'statement');
      expect(bodyStmts, greaterThanOrEqualTo(1),
          reason: 'expected body statements, got $bodyStmts');
    });

    test('parse def without parens', () {
      // `def foo` without `()` is valid Ruby — the parens are
      // optional in the grammar.
      final ast = parseRuby('def foo\nend');
      assertProgramRoot(ast);
      expect(findDefStatement(ast), isNotNull);
    });

    test('parse def with method level rescue', () {
      // Phase 16e — a `def` body may carry a trailing `rescue`
      // clause without an explicit `begin`.
      final ast = parseRuby('def f\n  x = 1\nrescue\n  y = 2\nend');
      final def = findDefStatement(ast);
      expect(def, isNotNull, reason: 'expected def_statement');
      expect(findDescendant(def!, 'rescue_clause'), isNotNull,
          reason: 'expected a rescue_clause under the def body');
    });

    test('parse def with method level ensure', () {
      // Phase 16e — a `def` body may carry a trailing `ensure` clause.
      final ast = parseRuby('def f\n  x = 1\nensure\n  y = 2\nend');
      final def = findDefStatement(ast);
      expect(def, isNotNull, reason: 'expected def_statement');
      expect(findDescendant(def!, 'ensure_clause'), isNotNull,
          reason: 'expected an ensure_clause under the def body');
    });

    test('parse def with typed rescue and ensure', () {
      // Phase 16e — full form: typed rescue + ensure on a method body.
      final ast = parseRuby(
          'def f\n  x = 1\nrescue IOError => e\n  log = e\nensure\n  done = 1\nend');
      final def = findDefStatement(ast);
      expect(def, isNotNull, reason: 'expected def_statement');
      expect(findDescendant(def!, 'rescue_clause'), isNotNull,
          reason: 'expected rescue_clause');
      expect(findDescendant(def, 'ensure_clause'), isNotNull,
          reason: 'expected ensure_clause');
    });
  });

  group('bare identifier bodies', () {
    test('bare identifier is valid def body', () {
      // `def f(a)\n a\nend` — the lone `a` used to eat the `end`.
      final ast = parseRuby('def f(a)\n  a\nend');
      expect(findStatementInner(ast, 'def_statement'), isNotNull,
          reason: 'bare-identifier method body must keep the def intact');
    });

    test('bare identifier is valid while body', () {
      final ast = parseRuby('while c\n  a\nend');
      expect(findStatementInner(ast, 'while_statement'), isNotNull,
          reason: 'bare-identifier while body must keep the while intact');
    });

    test('bare identifier is valid class body', () {
      final ast = parseRuby('class Foo\n  a\nend');
      expect(findStatementInner(ast, 'class_statement'), isNotNull,
          reason: 'bare-identifier class body must keep the class intact');
    });

    test('argless return does not eat end', () {
      // `return`'s optional expression must not consume the `end`.
      final ast = parseRuby('def f\n  return\nend');
      expect(findStatementInner(ast, 'def_statement'), isNotNull,
          reason: "argless return must not swallow the method's end");
    });

    test('value keywords still parse as expressions', () {
      // The guard excludes only *structural* keywords; the value
      // keywords `nil`/`true`/`false`/`self` must still stand alone.
      for (final src in ['x = nil', 'y = true', 'z = false', 'w = self']) {
        final ast = parseRuby(src);
        expect(countStatements(ast), greaterThanOrEqualTo(1),
            reason: 'value-keyword expression `$src` should still parse');
      }
    });

    test('value keyword as noparen argument still parses', () {
      // `puts nil` — a value keyword is a legitimate no-paren
      // argument and must survive the guard.
      final ast = parseRuby('puts nil');
      expect(countStatements(ast), greaterThanOrEqualTo(1),
          reason: '`puts nil` should parse');
    });
  });

  group('phase 6b conditionals', () {
    test('parse if with body', () {
      final ast = parseRuby('if x\n  y = 1\nend');
      assertProgramRoot(ast);
      final node = findStatementInner(ast, 'if_statement');
      expect(node, isNotNull, reason: 'expected if_statement');
      // The body has at least one `statement` subnode.
      expect(countChildRule(node!, 'statement'), greaterThanOrEqualTo(1));
    });

    test('parse if else', () {
      final ast = parseRuby('if x\n  y = 1\nelse\n  y = 2\nend');
      final node = findStatementInner(ast, 'if_statement');
      expect(node, isNotNull, reason: 'expected if_statement');
      final hasElse = node!.children
          .any((c) => c is ASTNode && c.ruleName == 'else_clause');
      expect(hasElse, isTrue, reason: 'expected else_clause subnode');
    });

    test('parse if elsif else', () {
      final ast =
          parseRuby('if x\n  a = 1\nelsif y\n  a = 2\nelse\n  a = 3\nend');
      final node = findStatementInner(ast, 'if_statement');
      expect(node, isNotNull, reason: 'expected if_statement');
      expect(countChildRule(node!, 'elsif_clause'), equals(1));
      final hasElse =
          node.children.any((c) => c is ASTNode && c.ruleName == 'else_clause');
      expect(hasElse, isTrue);
    });

    test('parse unless', () {
      final ast = parseRuby('unless x\n  y = 1\nend');
      expect(findStatementInner(ast, 'unless_statement'), isNotNull);
    });
  });

  group('phase 6c loops', () {
    test('parse while', () {
      final ast = parseRuby('while x\n  y = 1\nend');
      final node = findStatementInner(ast, 'while_statement');
      expect(node, isNotNull, reason: 'expected while_statement');
      expect(countChildRule(node!, 'statement'), greaterThanOrEqualTo(1));
    });

    test('parse until', () {
      final ast = parseRuby('until x\n  y = 1\nend');
      expect(findStatementInner(ast, 'until_statement'), isNotNull);
    });

    test('parse while empty body', () {
      // `while cond ; end` — zero-iteration body.
      final ast = parseRuby('while x\nend');
      expect(findStatementInner(ast, 'while_statement'), isNotNull);
    });
  });

  group('phase 6d array and hash literals', () {
    test('parse array literal', () {
      final ast = parseRuby('x = [1, 2, 3]');
      final arr = findDescendant(ast, 'array_literal');
      expect(arr, isNotNull, reason: 'expected array_literal');
      // Each element is an `expression` subnode.
      expect(countChildRule(arr!, 'expression'), equals(3));
    });

    test('parse empty array literal', () {
      final ast = parseRuby('x = []');
      expect(findDescendant(ast, 'array_literal'), isNotNull);
    });

    test('parse hash literal shorthand', () {
      final ast = parseRuby('x = {a: 1, b: 2}');
      final h = findDescendant(ast, 'hash_literal');
      expect(h, isNotNull, reason: 'expected hash_literal');
      expect(countChildRule(h!, 'hash_entry'), equals(2));
    });

    test('parse hash literal rocket', () {
      final ast = parseRuby('x = {a => 1}');
      final h = findDescendant(ast, 'hash_literal');
      expect(h, isNotNull, reason: 'expected hash_literal');
      expect(findDescendant(h!, 'hash_entry'), isNotNull,
          reason: 'expected hash_entry subnode');
    });
  });

  group('phase 6e symbol literals', () {
    test('parse symbol name', () {
      final ast = parseRuby('x = :foo');
      final sym = findDescendant(ast, 'symbol_literal');
      expect(sym, isNotNull, reason: 'expected symbol_literal');
      // The grammar puts COLON then NAME under the rule.
      expect(firstTokenValue(sym!, TokenType.name), equals('foo'));
    });

    test('parse symbol keyword', () {
      // `:def` — the symbol name happens to be a Ruby keyword.
      final ast = parseRuby('x = :def');
      expect(findDescendant(ast, 'symbol_literal'), isNotNull);
    });

    test('parse symbol quoted', () {
      final ast = parseRuby('x = :"hello world"');
      final sym = findDescendant(ast, 'symbol_literal');
      expect(sym, isNotNull, reason: 'expected symbol_literal');
      expect(firstTokenValue(sym!, TokenType.string), equals('hello world'));
    });
  });
}
