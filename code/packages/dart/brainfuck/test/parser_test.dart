/// Port of the reference `brainfuck` parser suite (16 tests).
library;

import 'package:coding_adventures_brainfuck/brainfuck.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:test/test.dart';

void assertProgramRoot(ASTNode ast) {
  expect(ast.ruleName, equals('program'),
      reason: "Expected root rule 'program', got '${ast.ruleName}'");
}

/// Whether a node with [targetRule] occurs anywhere in the tree.
bool findRule(ASTNode node, String targetRule) {
  if (node.ruleName == targetRule) return true;
  for (final child in node.children) {
    if (child is ASTNode && findRule(child, targetRule)) return true;
  }
  return false;
}

/// The number of nodes with [targetRule] anywhere in the tree.
int countRule(ASTNode node, String targetRule) {
  var count = node.ruleName == targetRule ? 1 : 0;
  for (final child in node.children) {
    if (child is ASTNode) count += countRule(child, targetRule);
  }
  return count;
}

String nestedLoopSource(int n) => '${'[' * n}+${']' * n}';

void main() {
  group('shapes', () {
    test('parse empty', () {
      final ast = parseBrainfuck('');
      assertProgramRoot(ast);
      expect(countRule(ast, 'instruction'), equals(0),
          reason: 'Empty program should have no instructions');
    });

    test('parse single command', () {
      final ast = parseBrainfuck('+');
      assertProgramRoot(ast);
      expect(findRule(ast, 'command'), isTrue,
          reason: "Expected a 'command' node");
      expect(findRule(ast, 'instruction'), isTrue,
          reason: "Expected an 'instruction' node");
    });

    test('parse all commands', () {
      for (final src in ['>', '<', '+', '-', '.', ',']) {
        final ast = parseBrainfuck(src);
        assertProgramRoot(ast);
        expect(findRule(ast, 'command'), isTrue,
            reason: "Expected 'command' for '$src'");
      }
    });

    test('parse multiple commands', () {
      final ast = parseBrainfuck('++>');
      assertProgramRoot(ast);
      expect(countRule(ast, 'instruction'), equals(3),
          reason: "Expected 3 instruction nodes for '++>'");
    });

    test('parse simple loop', () {
      final ast = parseBrainfuck('[+]');
      assertProgramRoot(ast);
      expect(findRule(ast, 'loop'), isTrue,
          reason: "Expected a 'loop' node in AST");
    });

    test('parse empty loop', () {
      final ast = parseBrainfuck('[]');
      assertProgramRoot(ast);
      expect(findRule(ast, 'loop'), isTrue,
          reason: "Expected a 'loop' node for '[]'");
    });

    test('parse nested loops', () {
      final ast = parseBrainfuck('[[+]]');
      assertProgramRoot(ast);
      expect(countRule(ast, 'loop'), equals(2),
          reason: "Expected 2 loop nodes for '[[+]]'");
    });

    test('parse canonical', () {
      final ast = parseBrainfuck('++[>+<-]');
      assertProgramRoot(ast);
      expect(findRule(ast, 'loop'), isTrue, reason: "Expected a 'loop' node");
      expect(findRule(ast, 'command'), isTrue,
          reason: "Expected 'command' nodes");
    });

    test('parse with comments', () {
      final commented = parseBrainfuck('++ add two [loop body >+<-] done');
      final uncommented = parseBrainfuck('++[>+<-]');
      expect(countRule(commented, 'instruction'),
          equals(countRule(uncommented, 'instruction')),
          reason:
              'Comment stripping should produce identical instruction count');
      expect(
          countRule(commented, 'loop'), equals(countRule(uncommented, 'loop')),
          reason: 'Comment stripping should produce identical loop count');
    });
  });

  group('errors and factory', () {
    test('parse unmatched open bracket', () {
      expect(() => parseBrainfuck('[+'), throwsA(anything),
          reason: "Unmatched '[' should fail");
    });

    test('parse unmatched close bracket', () {
      expect(() => parseBrainfuck('+]'), throwsA(anything),
          reason: "Unmatched ']' should fail");
    });

    test('create parser', () {
      final p = createBrainfuckParser('+');
      final ast = p.parse();
      expect(ast.ruleName, equals('program'));
    });

    test('parse deeply nested', () {
      final ast = parseBrainfuck('[[[+]]]');
      assertProgramRoot(ast);
      expect(countRule(ast, 'loop'), equals(3),
          reason: 'Expected 3 nested loops');
    });

    test('parse complex program', () {
      final ast = parseBrainfuck('+++++[->+<]');
      assertProgramRoot(ast);
      expect(findRule(ast, 'loop'), isTrue,
          reason: 'Expected at least one loop');
    });
  });

  group('depth guard', () {
    test('deeply nested input does not overflow', () {
      // 5000 levels must fail cleanly (or succeed) — never crash the
      // isolate. The reference runs this on a spawned thread and
      // asserts the join succeeds; Dart is single-threaded, so mere
      // survival (throw or return) is the equivalent assertion.
      try {
        parseBrainfuck(nestedLoopSource(5000));
      } on GrammarParseError {
        // Guard tripped: the expected clean failure.
      }
    });

    test('reasonable nesting stays under the cap', () {
      parseBrainfuck(nestedLoopSource(20));
    });
  });
}
