/// Mirrors of the reference `ruby-parser` unit suite, part 2:
/// classes, modules, inheritance, singleton classes, compound
/// assignment, scope resolution, and blocks.
library;

import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'ruby_parser_test.dart' as p1;

/// Collect the inner-rule name of every `statement` child directly
/// under [node]'s body (one level deep — does not recurse).
List<String> bodyInnerRuleNames(ASTNode node) {
  final out = <String>[];
  for (final c in node.children) {
    if (c is ASTNode && c.ruleName == 'statement') {
      for (final inner in c.children) {
        if (inner is ASTNode) {
          out.add(inner.ruleName);
          break;
        }
      }
    }
  }
  return out;
}

/// Direct child tokens of [node] whose value equals [value].
bool bodyHasTokenValue(ASTNode node, String value) {
  for (final c in node.children) {
    if (c is Token && c.value == value) {
      return true;
    }
  }
  return false;
}

/// Whether any token under [node] has [value].
bool treeHasTokenValue(ASTNode node, String value) {
  for (final c in node.children) {
    if (c is Token && c.value == value) {
      return true;
    }
    if (c is ASTNode && treeHasTokenValue(c, value)) {
      return true;
    }
  }
  return false;
}

/// Name tokens under a `block_params` node, excluding the `|` bars.
List<String> blockParamNames(ASTNode bp) => [
      for (final c in bp.children)
        if (c is Token && c.type == TokenType.name && c.value != '|') c.value,
    ];

void main() {
  group('phase 6f classes and modules', () {
    test('parse empty class', () {
      final ast = parseRuby('class Foo\nend');
      p1.assertProgramRoot(ast);
      final cls = p1.findStatementInner(ast, 'class_statement');
      expect(cls, isNotNull, reason: 'expected class_statement');
      // Class name is the first Name token.
      expect(p1.firstTokenValue(cls!, TokenType.name), equals('Foo'));
    });

    test('parse class with method body', () {
      // A class with a nested `def` — the inner statement is itself
      // a `def_statement` under the class body.
      final ast = parseRuby('class Foo\n  def bar\n  end\nend');
      final cls = p1.findStatementInner(ast, 'class_statement');
      expect(cls, isNotNull, reason: 'expected class_statement');
      // The body has at least one `statement` child.
      expect(p1.countChildRule(cls!, 'statement'), greaterThanOrEqualTo(1),
          reason: 'expected at least one body statement');
    });

    test('parse empty module', () {
      final ast = parseRuby('module M\nend');
      expect(p1.findStatementInner(ast, 'module_statement'), isNotNull);
    });

    test('parse module with assignment body', () {
      final ast = parseRuby('module M\n  x = 1\nend');
      final m = p1.findStatementInner(ast, 'module_statement');
      expect(m, isNotNull, reason: 'expected module_statement');
      expect(p1.countChildRule(m!, 'statement'), greaterThanOrEqualTo(1));
    });

    test('parse module name is first name token', () {
      // `module Config; end` — the module name is the first Name
      // token (the `module` keyword is a Keyword-type token).
      final ast = parseRuby('module Config\nend');
      final m = p1.findStatementInner(ast, 'module_statement');
      expect(m, isNotNull, reason: 'expected module_statement');
      expect(p1.firstTokenValue(m!, TokenType.name), equals('Config'));
    });

    test('parse module body with def', () {
      // A method def inside a module parses as a `def_statement`
      // body child (the lowerer hoists it to a top-level Function).
      final ast = parseRuby('module M\n  def helper\n  end\nend');
      final m = p1.findStatementInner(ast, 'module_statement');
      expect(m, isNotNull, reason: 'expected module_statement');
      final names = bodyInnerRuleNames(m!);
      expect(names.any((r) => r == 'def_statement'), isTrue,
          reason: 'expected a def_statement in the module body; got $names');
    });

    test('parse module body mixes def and assignment', () {
      // `module M; VERSION = 3; def helper; end; end` — the body
      // holds both an `assignment` (stays in ModuleDef.body) and a
      // `def_statement` (hoisted).
      final ast =
          parseRuby('module M\n  VERSION = 3\n  def helper\n  end\nend');
      final m = p1.findStatementInner(ast, 'module_statement');
      expect(m, isNotNull, reason: 'expected module_statement');
      final names = bodyInnerRuleNames(m!);
      expect(names.any((r) => r == 'assignment'), isTrue,
          reason: 'expected an assignment in the module body; got $names');
      expect(names.any((r) => r == 'def_statement'), isTrue,
          reason: 'expected a def_statement in the module body; got $names');
    });
  });

  group('phase 14a empty class lowering', () {
    test('parse empty class followed by top level stmt', () {
      // An empty class must not swallow a following top-level
      // statement: `class Foo\nend\nx = 1` parses to a
      // class_statement *and* leaves `x = 1` as a sibling
      // statement at the program root.
      final ast = parseRuby('class Foo\nend\nx = 1');
      final cls = p1.findStatementInner(ast, 'class_statement');
      expect(cls, isNotNull, reason: 'expected class_statement');
      // The empty class itself has no body statements.
      expect(p1.countChildRule(cls!, 'statement'), equals(0));
      // The trailing assignment survived as its own statement.
      expect(p1.findStatementInner(ast, 'assignment'), isNotNull,
          reason: 'trailing `x = 1` should parse as a sibling assignment');
    });

    test('parse empty class camelcase name', () {
      // Multi-character CamelCase class name — the first Name token
      // is the whole identifier, not a truncation, and the `class`
      // keyword (a Keyword-type token) is not mistaken for it.
      final ast = parseRuby('class WidgetFactory\nend');
      final cls = p1.findStatementInner(ast, 'class_statement');
      expect(cls, isNotNull, reason: 'expected class_statement');
      expect(p1.firstTokenValue(cls!, TokenType.name), equals('WidgetFactory'));
    });

    test('parse empty class has zero body statements', () {
      // The empty-body invariant the lowerer depends on: an empty
      // class has no `statement` children in its body.
      final ast = parseRuby('class Foo\nend');
      final cls = p1.findStatementInner(ast, 'class_statement');
      expect(cls, isNotNull, reason: 'expected class_statement');
      expect(p1.countChildRule(cls!, 'statement'), equals(0),
          reason: 'empty class should have no body statements');
    });
  });

  group('phase 14b class body mixing', () {
    test('parse class body mixes def and assignment', () {
      // `class Foo\n  MAX = 10\n  def bar\n  end\nend` — the body
      // has two statements: an `assignment` (MAX = 10) and a
      // `def_statement` (bar).
      final ast = parseRuby('class Foo\n  MAX = 10\n  def bar\n  end\nend');
      final cls = p1.findStatementInner(ast, 'class_statement');
      expect(cls, isNotNull, reason: 'expected class_statement');
      final names = bodyInnerRuleNames(cls!);
      expect(names.any((r) => r == 'assignment'), isTrue,
          reason: 'expected an assignment in the class body; got $names');
      expect(names.any((r) => r == 'def_statement'), isTrue,
          reason: 'expected a def_statement in the class body; got $names');
    });

    test('parse class body multiple assignments preserved', () {
      // Two executable statements parse as two distinct body
      // `statement` children, in source order.
      final ast = parseRuby('class Cfg\n  A = 1\n  B = 2\nend');
      final cls = p1.findStatementInner(ast, 'class_statement');
      expect(cls, isNotNull, reason: 'expected class_statement');
      expect(bodyInnerRuleNames(cls!), equals(['assignment', 'assignment']),
          reason:
              'expected two assignment statements in order; got ${bodyInnerRuleNames(cls)}');
    });

    test('parse nested class inside class body', () {
      // A class declared inside another class parses as a nested
      // `class_statement` body child.
      final ast = parseRuby('class Outer\n  class Inner\n  end\nend');
      final outer = p1.findStatementInner(ast, 'class_statement');
      expect(outer, isNotNull, reason: 'expected outer class_statement');
      final names = bodyInnerRuleNames(outer!);
      expect(names.any((r) => r == 'class_statement'), isTrue,
          reason:
              "expected a nested class_statement in Outer's body; got $names");
    });
  });

  group('phase 14c inheritance', () {
    test('parse class with superclass', () {
      // `class Dog < Animal\nend` parses to a class_statement whose
      // direct children include the `<` separator token and the
      // superclass Name token `Animal`.
      final ast = parseRuby('class Dog < Animal\nend');
      final cls = p1.findStatementInner(ast, 'class_statement');
      expect(cls, isNotNull, reason: 'expected class_statement');
      expect(bodyHasTokenValue(cls!, '<'), isTrue,
          reason:
              'expected a `<` superclass separator token in the class header');
      expect(bodyHasTokenValue(cls, 'Animal'), isTrue,
          reason:
              'expected the superclass name `Animal` token in the class header');
      // The empty subclass has no body statements.
      expect(p1.countChildRule(cls, 'statement'), equals(0),
          reason: 'empty subclass should have no body statements');
    });

    test('parse base class has no superclass separator', () {
      // A base class `class Widget\nend` has no `<` token — the
      // optional superclass clause matched zero times.
      final ast = parseRuby('class Widget\nend');
      final cls = p1.findStatementInner(ast, 'class_statement');
      expect(cls, isNotNull, reason: 'expected class_statement');
      expect(bodyHasTokenValue(cls!, '<'), isFalse,
          reason: 'base class must not carry a `<` superclass separator');
    });

    test('parse subclass with method body', () {
      // Inheritance composes with a non-empty body: `class Cat <
      // Animal; def meow; end; end` parses with the `<` separator
      // AND a def_statement body child.
      final ast = parseRuby('class Cat < Animal\n  def meow\n  end\nend');
      final cls = p1.findStatementInner(ast, 'class_statement');
      expect(cls, isNotNull, reason: 'expected class_statement');
      expect(bodyHasTokenValue(cls!, '<'), isTrue,
          reason: 'expected `<` separator');
      expect(bodyHasTokenValue(cls, 'Animal'), isTrue,
          reason: 'expected superclass `Animal`');
      final names = bodyInnerRuleNames(cls);
      expect(names.any((r) => r == 'def_statement'), isTrue,
          reason: 'expected a def_statement in the subclass body; got $names');
    });
  });

  group('phase 14e singleton class', () {
    test('parse singleton class of self', () {
      // `class << self; end` parses to a class_statement carrying a
      // `singleton_receiver` child (whose token is `self`), plus the
      // `<<` separator token.
      final ast = parseRuby('class << self\nend');
      final cls = p1.findStatementInner(ast, 'class_statement');
      expect(cls, isNotNull, reason: 'expected class_statement');
      expect(bodyHasTokenValue(cls!, '<<'), isTrue,
          reason: 'expected `<<` separator token');
      ASTNode? recv;
      for (final c in cls.children) {
        if (c is ASTNode && c.ruleName == 'singleton_receiver') {
          recv = c;
        }
      }
      expect(recv, isNotNull,
          reason: 'expected a singleton_receiver child node');
      String? recvTok;
      for (final c in recv!.children) {
        if (c is Token) {
          recvTok = c.value;
          break;
        }
      }
      expect(recvTok, equals('self'));
    });

    test('parse singleton class body with def', () {
      // A def inside a singleton class parses as a def_statement
      // body child (hoisted by the lowerer).
      final ast = parseRuby('class << self\n  def foo\n  end\nend');
      final cls = p1.findStatementInner(ast, 'class_statement');
      expect(cls, isNotNull, reason: 'expected class_statement');
      final names = bodyInnerRuleNames(cls!);
      expect(names.any((r) => r == 'def_statement'), isTrue,
          reason: 'expected a def_statement in the singleton body; got $names');
    });

    test('parse ordinary class has no singleton receiver', () {
      // Regression guard: `class Foo` must NOT carry a
      // singleton_receiver child (the singleton alternative must not
      // shadow the ordinary form).
      final ast = parseRuby('class Foo\nend');
      final cls = p1.findStatementInner(ast, 'class_statement');
      expect(cls, isNotNull, reason: 'expected class_statement');
      final hasRecv = cls!.children
          .any((c) => c is ASTNode && c.ruleName == 'singleton_receiver');
      expect(hasRecv, isFalse,
          reason: 'ordinary class must have no singleton_receiver child');
    });
  });

  group('phase 15a compound assignment', () {
    test('parse instance var compound assignment', () {
      // `@n += 1` parses as an assignment carrying the `@n` Name
      // token and the fused `+=` operator token.
      final ast = parseRuby('@n += 1');
      final asn = p1.findStatementInner(ast, 'assignment');
      expect(asn, isNotNull, reason: 'expected assignment');
      expect(bodyHasTokenValue(asn!, '@n'), isTrue,
          reason: 'expected the `@n` ivar Name token in the assignment header');
      expect(bodyHasTokenValue(asn, '+='), isTrue,
          reason: 'expected the fused `+=` compound-assign operator token');
    });

    test('parse class var compound assignment', () {
      // `@@n += 1` parses as an assignment carrying the `@@n` Name
      // token and the fused `+=` operator token.
      final ast = parseRuby('@@n += 1');
      final asn = p1.findStatementInner(ast, 'assignment');
      expect(asn, isNotNull, reason: 'expected assignment');
      expect(bodyHasTokenValue(asn!, '@@n'), isTrue,
          reason:
              'expected the `@@n` cvar Name token in the assignment header');
      expect(bodyHasTokenValue(asn, '+='), isTrue,
          reason: 'expected the fused `+=` compound-assign operator token');
    });

    test('parse constant assignment', () {
      // `MAX = 10` parses as an assignment carrying the
      // uppercase-initial `MAX` Name token.
      final ast = parseRuby('MAX = 10');
      final asn = p1.findStatementInner(ast, 'assignment');
      expect(asn, isNotNull, reason: 'expected assignment');
      expect(bodyHasTokenValue(asn!, 'MAX'), isTrue,
          reason:
              'expected the `MAX` constant Name token in the assignment header');
    });

    test('parse scope resolution foo bar', () {
      // `Foo::Bar` parses with a `scope_resolution` postfix node
      // carrying the `::` operator token and the `Bar` Name.
      final ast = parseRuby('Foo::Bar');
      final sr = p1.findDescendant(ast, 'scope_resolution');
      expect(sr, isNotNull, reason: 'expected scope_resolution node');
      expect(bodyHasTokenValue(sr!, '::'), isTrue,
          reason: 'scope_resolution should carry the `::` operator token');
      expect(bodyHasTokenValue(sr, 'Bar'), isTrue,
          reason: 'scope_resolution should carry the `Bar` Name token');
    });

    test('parse scope resolution chain', () {
      // `A::B::C` parses as a chain of TWO `scope_resolution` steps.
      final ast = parseRuby('A::B::C');
      final factor = p1.findDescendant(ast, 'factor');
      expect(factor, isNotNull, reason: 'expected factor node');
      final steps = p1.countChildRule(factor!, 'scope_resolution');
      expect(steps, equals(2),
          reason: 'A::B::C has two `::` steps; got $steps');
    });

    test('parse scope resolution then dot call', () {
      // `Foo::Bar.baz` mixes a `::` step and a `.` step under the
      // same factor postfix — both node kinds coexist.
      final ast = parseRuby('Foo::Bar.baz');
      final factor = p1.findDescendant(ast, 'factor');
      expect(factor, isNotNull, reason: 'expected factor node');
      expect(
          factor!.children
              .any((c) => c is ASTNode && c.ruleName == 'scope_resolution'),
          isTrue,
          reason: 'expected a scope_resolution step');
      expect(
          factor.children.any((c) => c is ASTNode && c.ruleName == 'dot_call'),
          isTrue,
          reason: 'expected a dot_call step');
    });
  });

  group('phase 6g blocks', () {
    test('parse method with do block no params', () {
      final ast = parseRuby('each do\n  puts 1\nend');
      final mwb = p1.findStatementInner(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block');
      ASTNode? block;
      for (final c in mwb!.children) {
        if (c is ASTNode && c.ruleName == 'block') {
          block = c;
        }
      }
      expect(block, isNotNull, reason: 'expected block subnode');
      expect(p1.findDescendant(block!, 'do_block'), isNotNull);
    });

    test('parse method with brace block', () {
      final ast = parseRuby('each { puts 1 }');
      final mwb = p1.findStatementInner(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block');
      expect(p1.findDescendant(mwb!, 'brace_block'), isNotNull);
    });

    test('parse do block with pipe params', () {
      final ast = parseRuby('each do |x|\n  puts x\nend');
      final mwb = p1.findStatementInner(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block');
      final bp = p1.findDescendant(mwb!, 'block_params');
      expect(bp, isNotNull, reason: 'expected block_params');
      expect(blockParamNames(bp!), equals(['x']));
    });

    test('parse brace block with two pipe params', () {
      final ast = parseRuby('each { |x, y| x + y }');
      final mwb = p1.findStatementInner(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block');
      final bp = p1.findDescendant(mwb!, 'block_params');
      expect(bp, isNotNull, reason: 'expected block_params');
      expect(blockParamNames(bp!), equals(['x', 'y']));
    });
  });

  group('phase 21a block locals', () {
    test('parse brace block with one block local', () {
      final ast = parseRuby('each { |x; y| x }');
      final mwb = p1.findStatementInner(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block');
      final bp = p1.findDescendant(mwb!, 'block_params');
      expect(bp, isNotNull, reason: 'expected block_params');
      // The `;` Semicolon token survives inside block_params.
      expect(
          bp!.children.any((c) => c is Token && c.type == TokenType.semicolon),
          isTrue);
      // Both `x` (param) and `y` (block-local) appear as Name tokens.
      expect(blockParamNames(bp), equals(['x', 'y']));
    });

    test('parse do block with two block locals', () {
      final ast = parseRuby('each do |a; b, c|\n  puts a\nend');
      final mwb = p1.findStatementInner(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block');
      final bp = p1.findDescendant(mwb!, 'block_params');
      expect(bp, isNotNull, reason: 'expected block_params');
      expect(blockParamNames(bp!), equals(['a', 'b', 'c']));
    });

    test('parse block without locals has no semicolon', () {
      // Regression: a plain `|x, y|` block must NOT contain a
      // Semicolon token in its block_params (the `;` clause is
      // optional).
      final ast = parseRuby('each { |x, y| x }');
      final mwb = p1.findStatementInner(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block');
      final bp = p1.findDescendant(mwb!, 'block_params');
      expect(bp, isNotNull, reason: 'expected block_params');
      expect(
          bp!.children.any((c) => c is Token && c.type == TokenType.semicolon),
          isFalse);
    });
  });

  group('phase 21b numbered params', () {
    test('parse block with numbered param parses', () {
      final ast = parseRuby('each { puts(_1) }');
      final mwb = p1.findStatementInner(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block');
      // No explicit pipe header.
      expect(p1.findDescendant(mwb!, 'block_params'), isNull);
      // The `_1` Name token reaches the block body.
      expect(treeHasTokenValue(mwb, '_1'), isTrue);
    });

    test('parse block with two numbered params parses', () {
      final ast = parseRuby('each { puts(_1 + _2) }');
      final mwb = p1.findStatementInner(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block');
      expect(p1.findDescendant(mwb!, 'block_params'), isNull);
      expect(treeHasTokenValue(mwb, '_1'), isTrue);
      expect(treeHasTokenValue(mwb, '_2'), isTrue);
    });

    test('parse do block with numbered param parses', () {
      final ast = parseRuby('each do\n  puts(_1)\nend');
      final mwb = p1.findStatementInner(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block');
      expect(p1.findDescendant(mwb!, 'do_block'), isNotNull);
      expect(treeHasTokenValue(mwb, '_1'), isTrue);
    });
  });

  group('phase 21c implicit it', () {
    test('parse block with implicit it parses', () {
      final ast = parseRuby('each { puts(it) }');
      final mwb = p1.findStatementInner(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block');
      expect(p1.findDescendant(mwb!, 'block_params'), isNull);
      expect(treeHasTokenValue(mwb, 'it'), isTrue);
    });

    test('parse do block with implicit it parses', () {
      final ast = parseRuby('each do\n  puts(it)\nend');
      final mwb = p1.findStatementInner(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block');
      expect(p1.findDescendant(mwb!, 'do_block'), isNotNull);
      expect(treeHasTokenValue(mwb, 'it'), isTrue);
    });

    test('parse block with it dot method parses', () {
      // `it.foo` — `it` as a receiver still parses; the `it` token
      // is present in the block body.
      final ast = parseRuby('each { puts(it.foo) }');
      final mwb = p1.findStatementInner(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block');
      expect(treeHasTokenValue(mwb!, 'it'), isTrue);
    });

    test('parse method call with args and block', () {
      final ast = parseRuby('each(1, 2) { puts 1 }');
      final mwb = p1.findStatementInner(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block');
      final hasArgs =
          mwb!.children.any((c) => c is ASTNode && c.ruleName == 'expression');
      final hasBlock = p1.findDescendant(mwb, 'brace_block') != null;
      expect(hasArgs && hasBlock, isTrue);
    });

    test('parse hash literal still works at statement position', () {
      final ast = parseRuby('x = {a: 1}');
      expect(p1.findDescendant(ast, 'hash_literal'), isNotNull);
      expect(p1.findDescendant(ast, 'brace_block'), isNull);
    });
  });
}
