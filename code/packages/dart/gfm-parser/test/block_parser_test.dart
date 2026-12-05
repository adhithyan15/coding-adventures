/// Unit tests for the block parser, mirroring the reference suite
/// (9 tests). Private helpers port as dump-verified behavioral mirrors.
library;

import 'package:coding_adventures_document_ast/document_ast.dart';
import 'package:coding_adventures_gfm_parser/gfm_parser.dart';
import 'package:test/test.dart';

void main() {
  group('block parser', () {
    test('blank lines vanish, text stays', () {
      // Behavioral mirror of is_blank("", "  " true; "x" false).
      expect(parse('   \n').children.length, equals(0));
      final doc = parse('x\n');
      expect(doc.children.length, equals(1));
      expect(doc.children[0], equals(ParagraphNode([TextNode('x')])));
    });

    test('indent gates code blocks', () {
      // Behavioral mirror of indent_of("  hello") == 2, ("\thello") == 4.
      final para = parse('  x\n');
      expect(para.children[0], isA<ParagraphNode>());
      final code = parse('\tx\n');
      expect(code.children[0], isA<CodeBlockNode>());
    });

    test('thematic breaks', () {
      final dashes = parse('---\n');
      expect(dashes.children[0], isA<ThematicBreakNode>());
      final stars = parse('* * *\n');
      expect(stars.children[0], isA<ThematicBreakNode>());
      final notBreak = parse('--\n');
      expect(notBreak.children[0], isA<ParagraphNode>());
    });

    test('atx headings', () {
      final h1 = parse('# Hello\n');
      expect(h1.children[0], equals(HeadingNode(1, [TextNode('Hello')])));
      final h2 = parse('## Foo ##\n');
      expect(h2.children[0], equals(HeadingNode(2, [TextNode('Foo')])));
      final notHeading = parse('not\n');
      expect(notHeading.children[0], isA<ParagraphNode>());
    });

    test('unordered list marker', () {
      final m = parseListMarker('- item')!;
      expect(m.ordered, isFalse);
      expect(m.marker, equals(0x2D));
    });

    test('ordered list marker', () {
      final m = parseListMarker('1. item')!;
      expect(m.ordered, isTrue);
      expect(m.start, equals(1));
    });

    test('simple document', () {
      final doc = parse('# Hello\n\nWorld\n');
      expect(doc.children.length, equals(2));
      expect(doc.children[0], isA<HeadingNode>());
      expect(doc.children[1], isA<ParagraphNode>());
    });

    test('code block', () {
      final doc = parse('```rust\nlet x = 1;\n```\n');
      expect(doc.children.length, equals(1));
      final first = doc.children[0];
      if (first is! CodeBlockNode) fail('got $first');
      expect(first.language, equals('rust'));
      expect(first.value, contains('let x = 1;'));
    });

    test('thematic break document', () {
      final doc = parse('---\n');
      expect(doc.children.length, equals(1));
      expect(doc.children[0], isA<ThematicBreakNode>());
    });
  });
}
