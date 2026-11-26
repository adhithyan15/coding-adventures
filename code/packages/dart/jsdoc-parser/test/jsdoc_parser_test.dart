/// Port of the reference `rust/jsdoc-parser` unit suite (all 13
/// tests, with the 48/49 graceful-degradation boundary re-measured
/// on this engine: 48 levels keep a genuine `parenthesized_type`
/// node, 49 degrade to `unknown_tag` — identical to the reference)
/// plus nullable-twin tests.
library;

import 'package:coding_adventures_jsdoc_parser/jsdoc_parser.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:test/test.dart';

/// Render rule names plus token types and values, in tree order —
/// the equivalent of the reference's `{ ast }` debug dump for
/// "the tree mentions X somewhere" assertions.
String dumpTree(ASTNode node) {
  final out = <String>[];
  void walk(Object current) {
    if (current is Token) {
      out.add(current.type);
      out.add(current.value);
    } else if (current is ASTNode) {
      out.add(current.ruleName);
      for (final child in current.children) {
        walk(child);
      }
    }
  }

  walk(node);
  return out.join(' ');
}

bool hasRule(ASTNode node, String target) {
  if (node.ruleName == target) return true;
  return node.children.any((c) => c is ASTNode && hasRule(c, target));
}

String nestedParenTypeSource(int n) => '@type {${'(' * n}Foo${')' * n}}\n';

void main() {
  group('reference suite', () {
    test('parses empty document', () {
      expect(parseJsdoc('').ruleName, equals('document'));
    });

    test('parses type tag', () {
      final ast = parseJsdoc('@type {number}\n');
      expect(ast.ruleName, equals('document'));
      // The tree should mention the AT_TAG token's text somewhere.
      expect(dumpTree(ast), contains('@type'));
    });

    test('parses returns tag', () {
      final ast = parseJsdoc('@returns {string}\n');
      expect(ast.ruleName, equals('document'));
    });

    test('parses param tag with name', () {
      final ast = parseJsdoc('@param {string} name\n');
      expect(ast.ruleName, equals('document'));
      expect(dumpTree(ast), contains('@param'));
      expect(dumpTree(ast), contains('name'));
    });

    test('parses multiple tags', () {
      final ast = parseJsdoc('@param {string} name\n@returns {boolean}\n');
      expect(ast.ruleName, equals('document'));
      expect(dumpTree(ast), contains('@param'));
      expect(dumpTree(ast), contains('@returns'));
    });

    test('parses nullable type', () {
      final ast = parseJsdoc('@type {?Foo}\n');
      expect(ast.ruleName, equals('document'));
    });

    test('parses array type', () {
      final ast = parseJsdoc('@type {string[]}\n');
      expect(ast.ruleName, equals('document'));
    });

    test('parses dotted nominal type', () {
      final ast = parseJsdoc('@type {Foo.Bar.Baz}\n');
      expect(ast.ruleName, equals('document'));
    });

    test('unknown tag is tolerated', () {
      // @throws isn't in the v1 named-tag list, but the unknown_tag
      // rule should sweep it up so the parse still succeeds.
      final ast = parseJsdoc('@throws {Error} when bad\n');
      expect(ast.ruleName, equals('document'));
      expect(dumpTree(ast), contains('@throws'));
    });

    test('create jsdoc parser returns working parser', () {
      final ast = createJsdocParser('@type {string}\n').parse();
      expect(ast.ruleName, equals('document'));
    });

    test('deeply nested input does not overflow', () {
      // Unlike every sibling crate's depth test, this asserts
      // "does not crash" rather than "returns Err": unknown_tag's
      // deliberate catch-all means over-cap input still parses
      // (degraded), just with a different tree shape.
      final ast = parseJsdoc(nestedParenTypeSource(5000));
      expect(ast.ruleName, equals('document'));
      expect(hasRule(ast, 'unknown_tag'), isTrue);
      expect(tryParseJsdoc(nestedParenTypeSource(5000)) != null, isTrue);
    });

    test('cap trips before overflow on the isolate', () {
      // The Dart equivalent of the reference's default-stack-thread
      // test: far-too-deep input completes without stack exhaustion
      // on the ordinary event loop, and the isolate stays healthy
      // afterwards.
      final ast = parseJsdoc(nestedParenTypeSource(5000));
      expect(hasRule(ast, 'unknown_tag'), isTrue);
      expect(parseJsdoc('@type {number}\n').ruleName, equals('document'));
    });

    test('reasonable nesting stays under the cap', () {
      // 10 levels keep a genuine parenthesized_type node, not the
      // unknown_tag fallback.
      final ast = parseJsdoc(nestedParenTypeSource(10));
      expect(hasRule(ast, 'parenthesized_type'), isTrue);
      expect(hasRule(ast, 'unknown_tag'), isFalse);
    });

    test('graceful degradation boundary is forty-eight levels', () {
      // Re-measured on this engine via scratch probe, identical to
      // the reference: 48 keeps the genuine node, 49 degrades.
      final genuine = parseJsdoc(nestedParenTypeSource(48));
      expect(hasRule(genuine, 'parenthesized_type'), isTrue);
      expect(hasRule(genuine, 'unknown_tag'), isFalse);
      final degraded = parseJsdoc(nestedParenTypeSource(49));
      expect(hasRule(degraded, 'parenthesized_type'), isFalse);
      expect(hasRule(degraded, 'unknown_tag'), isTrue);
    });
  });

  group('twins', () {
    test('nullable twin null-agrees with the throwing API', () {
      expect(tryParseJsdoc('@type {number}\n') != null, isTrue);
      // The catch-all sweeps even an unclosed brace (measured);
      // genuinely unstructured input still fails.
      expect(tryParseJsdoc('@type {number\n') != null, isTrue);
      expect(tryParseJsdoc('}\n'), isNull);
      expect(() => parseJsdoc('}\n'), throwsA(isA<GrammarParseError>()));
      expect(tryParseJsdoc(nestedParenTypeSource(5000)) != null, isTrue);
    });
  });
}
