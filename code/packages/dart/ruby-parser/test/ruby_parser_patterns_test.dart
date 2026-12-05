/// Mirrors of the reference `ruby-parser` unit suite, part 11:
/// refinements, endless def, and pattern matching.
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

void main() {
  group('dir rest', () {
    test('parse dir keyword in call arg', () {
      // `puts(__dir__)` — `__dir__` parses as a call argument
      // expression (factor → NAME).
      final ast = parseRuby('puts(__dir__)\n');
      expect(p2.treeHasTokenValue(ast, '__dir__'), isTrue,
          reason: 'expected `__dir__` token in the `puts(__dir__)` call args');
    });

    test('parse dir keyword in assignment rhs', () {
      // `d = __dir__` — `__dir__` parses as the assignment RHS
      // expression.
      final ast = parseRuby('d = __dir__\n');
      expect(p2.treeHasTokenValue(ast, 'd'), isTrue,
          reason: 'expected LHS name `d` in the assignment');
      expect(p2.treeHasTokenValue(ast, '__dir__'), isTrue,
          reason: 'expected `__dir__` token as the assignment RHS');
    });
  });

  group('phase 26 refinements', () {
    test('parse using is method call no paren', () {
      // Phase 26a (FC) — `using Mod` is an ordinary paren-less
      // method call (`using` is a method, not a keyword).
      final ast = parseRuby('using Foo\n');
      expect(p1.findDescendant(ast, 'method_call_no_paren'), isNotNull,
          reason: 'expected `using Foo` to parse as method_call_no_paren');
    });

    test('parse using carries callee and module', () {
      // Both the `using` callee and the `Foo` module operand must
      // appear in the parse tree.
      final ast = parseRuby('using Foo\n');
      expect(p2.treeHasTokenValue(ast, 'using'), isTrue,
          reason: 'expected the `using` callee token in the tree');
      expect(p2.treeHasTokenValue(ast, 'Foo'), isTrue,
          reason: 'expected the `Foo` module operand token in the tree');
    });

    test('parse using scoped module', () {
      // `using Foo::Bar` — the operand may be a scoped constant.
      final ast = parseRuby('using Foo::Bar\n');
      expect(p1.findDescendant(ast, 'method_call_no_paren'), isNotNull,
          reason: 'expected `using Foo::Bar` to parse as method_call_no_paren');
      expect(p2.treeHasTokenValue(ast, 'Bar'), isTrue,
          reason: 'expected the scoped `Bar` operand token in the tree');
    });

    test('parse refine is method with block', () {
      // Phase 26b (FC) — `refine(Class) do ... end` is a
      // block-taking method call.
      final ast = parseRuby('refine(String) do\n  1\nend\n');
      expect(p1.findDescendant(ast, 'method_with_block'), isNotNull,
          reason:
              'expected `refine(String) do…end` to parse as method_with_block');
    });

    test('parse refine carries callee and class', () {
      // Both the `refine` callee and the `String` target-class
      // operand must appear in the parse tree.
      final ast = parseRuby('refine(String) do\n  1\nend\n');
      expect(p2.treeHasTokenValue(ast, 'refine'), isTrue,
          reason: 'expected the `refine` callee token in the tree');
      expect(p2.treeHasTokenValue(ast, 'String'), isTrue,
          reason: 'expected the `String` target-class token in the tree');
    });

    test('parse refine has block subnode', () {
      // The trailing `do … end` must parse into a `block` subnode
      // under the method_with_block.
      final ast = parseRuby('refine(String) do\n  1\nend\n');
      final mwb = p1.findDescendant(ast, 'method_with_block');
      expect(mwb, isNotNull, reason: 'expected method_with_block node');
      expect(p1.findDescendant(mwb!, 'block'), isNotNull,
          reason:
              'expected a `block` subnode under the refine method_with_block');
    });
  });

  group('phase 7c endless def', () {
    test('parse endless def no params', () {
      // `def hello = 1` — endless method with no parameters.
      final ast = parseRuby('def hello = 1');
      final d = p1.findDescendant(ast, 'endless_def_statement');
      expect(d, isNotNull, reason: 'expected endless_def_statement node');
      // The method-name Name token should be present.
      expect(p2.treeHasTokenValue(d!, 'hello'), isTrue);
      // No params subnode for the bare form.
      expect(p1.findDescendant(d, 'params'), isNull,
          reason: 'expected no params subnode for `def hello = 1`');
    });

    test('parse endless def with params', () {
      // `def add(x, y) = x + y` — endless method with two
      // parameters.
      final ast = parseRuby('def add(x, y) = x + y');
      final d = p1.findDescendant(ast, 'endless_def_statement');
      expect(d, isNotNull, reason: 'expected endless_def_statement node');
      final p = p1.findDescendant(d!, 'params');
      expect(p, isNotNull, reason: 'expected params subnode');
      expect(p1.countChildRule(p!, 'param'), equals(2),
          reason: 'expected 2 params');
      // The body expression should be present.
      expect(p1.findDescendant(d, 'expression'), isNotNull);
    });

    test('parse endless def does not break block def', () {
      // Regression: putting `endless_def_statement` first in the
      // alternation must not break the existing block-bodied def
      // form when there's no `=` after the signature.
      final ast = parseRuby('def greet\n  puts(1)\nend');
      expect(p1.findDescendant(ast, 'def_statement'), isNotNull,
          reason:
              'expected def_statement (block-bodied) — endless variant must fall through');
      // The endless form should NOT have matched.
      expect(p1.findDescendant(ast, 'endless_def_statement'), isNull,
          reason: 'block-bodied def must not match endless_def_statement');
    });
  });

  group('phase 7d patterns', () {
    ASTNode patternOf(String source) {
      final ast = parseRuby(source);
      final cs = p1.findDescendant(ast, 'case_statement');
      expect(cs, isNotNull, reason: 'case_statement');
      final inc = p1.findDescendant(cs!, 'in_clause');
      expect(inc, isNotNull, reason: 'in_clause');
      final pat = p1.findDescendant(inc!, 'pattern');
      expect(pat, isNotNull, reason: 'pattern');
      return pat!;
    }

    test('parse pin pattern', () {
      // Phase FC — `in ^x` parses as a `pin_pattern` carrying the
      // pinned name `x`.
      final pat = patternOf('case y\nin ^x\n  puts(1)\nend');
      expect(p1.findDescendant(pat, 'pin_pattern'), isNotNull,
          reason: 'expected pin_pattern for `in ^x`');
      expect(p2.treeHasTokenValue(pat, 'x'), isTrue,
          reason: 'expected pinned name `x`');
    });

    test('parse class pattern', () {
      // Phase FC — `in Foo(a)` parses as a `class_pattern` with
      // the class name and an inner positional pattern.
      final pat = patternOf('case y\nin Foo(a)\n  puts(1)\nend');
      final cp = p1.findDescendant(pat, 'class_pattern');
      expect(cp, isNotNull, reason: 'expected class_pattern');
      expect(p2.treeHasTokenValue(cp!, 'Foo'), isTrue,
          reason: 'expected class name `Foo`');
      expect(p2.treeHasTokenValue(cp, 'a'), isTrue,
          reason: 'expected inner operand `a`');
    });

    test('parse bare constant is binding not class pattern', () {
      // A bare constant `Foo` (no parens) must still parse as a
      // `binding_pattern`, not a `class_pattern`.
      final pat = patternOf('case y\nin Foo\n  puts(1)\nend');
      expect(p1.findDescendant(pat, 'class_pattern'), isNull,
          reason: 'bare `Foo` must not parse as class_pattern');
      expect(p1.findDescendant(pat, 'binding_pattern'), isNotNull,
          reason: 'bare `Foo` should parse as binding_pattern');
    });

    test('parse case in with literal pattern', () {
      // `case x; in 1; puts("one"); end` — literal-pattern clause.
      final pat = patternOf('case x\nin 1\n  puts("one")\nend');
      expect(p1.findDescendant(pat, 'literal_pattern'), isNotNull,
          reason: 'expected literal_pattern for `in 1`');
    });

    test('parse case in with binding pattern', () {
      // `case x; in y; puts(y); end` — bare-name binding pattern.
      final pat = patternOf('case x\nin y\n  puts(y)\nend');
      expect(p1.findDescendant(pat, 'binding_pattern'), isNotNull,
          reason: 'expected binding_pattern for `in y`');
    });

    test('parse case in with array pattern', () {
      // `case x; in [1, 2]; puts("pair"); end` — array pattern.
      final pat = patternOf('case x\nin [1, 2]\n  puts("pair")\nend');
      expect(p1.findDescendant(pat, 'array_pattern'), isNotNull,
          reason: 'expected array_pattern for `in [1, 2]`');
    });

    test('parse array pattern with named splat', () {
      // Phase FC — `in [a, *rest, b]` parses with a
      // `splat_pattern` carrying the rest name, plus the fixed
      // elements.
      final ast = parseRuby('case y\nin [a, *rest, b]\n  puts(1)\nend');
      final pat = p1.findDescendant(ast, 'array_pattern');
      expect(pat, isNotNull, reason: 'array_pattern');
      expect(p1.findDescendant(pat!, 'splat_pattern'), isNotNull,
          reason: 'expected splat_pattern in `[a, *rest, b]`');
      for (final tok in ['a', 'rest', 'b']) {
        expect(p2.treeHasTokenValue(pat, tok), isTrue,
            reason: 'expected `$tok` in pattern');
      }
    });

    test('parse array find pattern two splats', () {
      // `in [*, x, *]` (find pattern) parses with two
      // splat_patterns.
      final ast = parseRuby('case y\nin [*, x, *]\n  puts(1)\nend');
      final pat = p1.findDescendant(ast, 'array_pattern');
      expect(pat, isNotNull, reason: 'array_pattern');
      expect(countDescendants(pat!, 'splat_pattern'), equals(2),
          reason: 'expected two splat_patterns in find pattern');
      expect(p2.treeHasTokenValue(pat, 'x'), isTrue,
          reason: 'expected the `x` element');
    });

    test('parse array anonymous splat', () {
      // `in [10, *]` — a trailing anonymous splat parses.
      final ast = parseRuby('case y\nin [10, *]\n  puts(1)\nend');
      final pat = p1.findDescendant(ast, 'array_pattern');
      expect(pat, isNotNull, reason: 'array_pattern');
      expect(p1.findDescendant(pat!, 'splat_pattern'), isNotNull,
          reason: 'expected splat_pattern for trailing `*`');
    });

    test('parse case in with hash pattern', () {
      // `case x; in {name: y}; puts(y); end` — hash pattern.
      final pat = patternOf('case x\nin {name: y}\n  puts(y)\nend');
      expect(p1.findDescendant(pat, 'hash_pattern'), isNotNull,
          reason: 'expected hash_pattern for `in {name: y}`');
    });
  });
}
